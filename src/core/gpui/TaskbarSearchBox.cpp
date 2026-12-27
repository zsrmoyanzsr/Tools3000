#include "core/gpui/TaskbarSearchBox.h"

#include <objidl.h>
#include <gdiplus.h>
#include <shellapi.h>
#include <windowsx.h>

#include "core/logger/Logger.h"
#include "core/utils/DpiUtils.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <iterator>
#include <memory>
#include <mutex>
#include <string>

#pragma comment(lib, "gdiplus.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "advapi32.lib")

namespace tools3000::core::gpui {

namespace {

constexpr wchar_t kTaskbarBoxClass[] = L"Tools3000_TaskbarSearchBox";
constexpr wchar_t kTaskbarBoxTitle[] = L"Qiankun Search";
// Test-only activation message used by isolated acceptance runs; gated by TOOLS3000_ALLOW_INJECTED_KEYBOARD.
constexpr UINT kTaskbarBoxTestActivateMsg = WM_APP + 191;

constexpr UINT_PTR kTimerReposition = 1;
constexpr UINT_PTR kTimerAnimation = 2;
constexpr UINT kRepositionIntervalMs = 2000;
constexpr UINT kAnimationIntervalMs = 16;
// Theme / TaskbarAl registry values are event-driven; keep a low-frequency
// fallback for Explorer versions that do not broadcast a settings change.
constexpr uint32_t kRegistryRefreshEveryTicks = 15;

struct GdiplusProcessGuard {
    ULONG_PTR token = 0;
    bool ok = false;

    GdiplusProcessGuard() {
        Gdiplus::GdiplusStartupInput input;
        ok = Gdiplus::GdiplusStartup(&token, &input, nullptr) == Gdiplus::Ok;
    }

    // Intentionally never calls GdiplusShutdown: other Tools3000 modules
    // share the process-wide GDI+ runtime and may still be drawing.
    ~GdiplusProcessGuard() = default;
};

bool ensureGdiplus() {
    static const GdiplusProcessGuard guard;
    return guard.ok;
}

int scaleDip(int dip, int dpi) noexcept {
    const double scale = std::clamp(static_cast<double>(dpi) / 96.0, 1.0, 5.0);
    return std::max(1, static_cast<int>(std::lround(static_cast<double>(dip) * scale)));
}

TaskbarBoxRect fromRect(const RECT& rc) noexcept {
    return TaskbarBoxRect{rc.left, rc.top, rc.right, rc.bottom};
}

TaskbarBoxRect unionRect(const TaskbarBoxRect& a, const TaskbarBoxRect& b) noexcept {
    if (a.empty()) return b;
    if (b.empty()) return a;
    return TaskbarBoxRect{
        std::min(a.left, b.left),
        std::min(a.top, b.top),
        std::max(a.right, b.right),
        std::max(a.bottom, b.bottom),
    };
}

TaskbarBoxRect expandRect(const TaskbarBoxRect& r, int amount) noexcept {
    if (r.empty()) return r;
    return TaskbarBoxRect{r.left - amount, r.top - amount, r.right + amount, r.bottom + amount};
}

bool overlapsWithGap(const TaskbarBoxRect& a, const TaskbarBoxRect& b, int gap) noexcept {
    if (a.empty() || b.empty()) return false;
    const TaskbarBoxRect expanded = expandRect(b, gap);
    return a.intersects(expanded);
}

void addRoundedRect(Gdiplus::GraphicsPath& path, const Gdiplus::RectF& rect, float radius) {
    const float r = std::clamp(radius, 0.0f, std::min(rect.Width, rect.Height) * 0.5f);
    if (r <= 0.5f) {
        path.AddRectangle(rect);
        return;
    }
    const float d = r * 2.0f;
    path.AddArc(rect.X, rect.Y, d, d, 180.0f, 90.0f);
    path.AddArc(rect.X + rect.Width - d, rect.Y, d, d, 270.0f, 90.0f);
    path.AddArc(rect.X + rect.Width - d, rect.Y + rect.Height - d, d, d, 0.0f, 90.0f);
    path.AddArc(rect.X, rect.Y + rect.Height - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

Gdiplus::Color blendColor(
    const Gdiplus::Color& from, const Gdiplus::Color& to, float t) noexcept {
    const float k = std::clamp(t, 0.0f, 1.0f);
    auto mix = [k](BYTE a, BYTE b) -> BYTE {
        return static_cast<BYTE>(std::lround(static_cast<float>(a) + (static_cast<float>(b) - static_cast<float>(a)) * k));
    };
    return Gdiplus::Color(
        mix(from.GetA(), to.GetA()),
        mix(from.GetR(), to.GetR()),
        mix(from.GetG(), to.GetG()),
        mix(from.GetB(), to.GetB()));
}

std::unique_ptr<Gdiplus::FontFamily> pickUiFontFamily() {
    auto tryFamily = [](const wchar_t* name) -> std::unique_ptr<Gdiplus::FontFamily> {
        auto family = std::make_unique<Gdiplus::FontFamily>(name);
        if (family->GetLastStatus() == Gdiplus::Ok && family->IsAvailable()) {
            return family;
        }
        return nullptr;
    };
    if (auto family = tryFamily(L"Microsoft YaHei UI")) return family;
    if (auto family = tryFamily(L"Segoe UI")) return family;
    return nullptr;
}

struct ChildProbe {
    const wchar_t* className = nullptr;
    TaskbarBoxRect rect;
    bool found = false;
};

BOOL CALLBACK enumChildProbeProc(HWND hwnd, LPARAM lParam) {
    auto* probe = reinterpret_cast<ChildProbe*>(lParam);
    if (!probe || !probe->className) return TRUE;
    wchar_t className[128]{};
    if (GetClassNameW(hwnd, className, 128) == 0) return TRUE;
    if (_wcsicmp(className, probe->className) != 0) return TRUE;
    if (!IsWindowVisible(hwnd)) return TRUE;
    RECT rc{};
    if (!GetWindowRect(hwnd, &rc)) return TRUE;
    const TaskbarBoxRect rect = fromRect(rc);
    if (rect.empty()) return TRUE;
    probe->rect = rect;
    probe->found = true;
    return FALSE;
}

TaskbarBoxRect probeChildRect(HWND parent, const wchar_t* className) {
    ChildProbe probe{};
    probe.className = className;
    EnumChildWindows(parent, enumChildProbeProc, reinterpret_cast<LPARAM>(&probe));
    return probe.found ? probe.rect : TaskbarBoxRect{};
}

bool readRegistryDword(HKEY root, const wchar_t* subKey, const wchar_t* valueName, DWORD& value) noexcept {
    DWORD size = sizeof(value);
    value = 0;
    return RegGetValueW(root, subKey, valueName, RRF_RT_REG_DWORD, nullptr, &value, &size) == ERROR_SUCCESS;
}

bool foregroundIsFullscreenApp(HWND tray, const TaskbarBoxRect& monitor) noexcept {
    if (monitor.empty()) return false;
    const HWND foreground = GetForegroundWindow();
    if (!foreground || foreground == tray) return false;
    wchar_t className[64]{};
    if (GetClassNameW(foreground, className, 64) > 0) {
        if (_wcsicmp(className, L"Shell_TrayWnd") == 0 ||
            _wcsicmp(className, L"Progman") == 0 ||
            _wcsicmp(className, L"WorkerW") == 0) {
            return false;
        }
    }
    RECT rc{};
    if (!GetWindowRect(foreground, &rc)) return false;
    return rc.left <= monitor.left && rc.top <= monitor.top &&
           rc.right >= monitor.right && rc.bottom >= monitor.bottom;
}

}  // namespace

// ─────────────────────────────────────────────────────────────────────────────
// Pure geometry / placement helpers
// ─────────────────────────────────────────────────────────────────────────────

TaskbarBoxEdge detectTaskbarBoxEdge(
    const TaskbarBoxRect& taskbar, const TaskbarBoxRect& monitor) noexcept {
    if (taskbar.width() >= taskbar.height()) {
        const int taskbarCenter = taskbar.top + taskbar.height() / 2;
        const int monitorCenter = monitor.empty()
            ? (taskbar.top < 100 ? 0 : 1080)
            : monitor.top + monitor.height() / 2;
        return taskbarCenter <= monitorCenter ? TaskbarBoxEdge::Top : TaskbarBoxEdge::Bottom;
    }
    const int taskbarCenter = taskbar.left + taskbar.width() / 2;
    const int monitorCenter = monitor.empty()
        ? (taskbar.left < 100 ? 0 : 1920)
        : monitor.left + monitor.width() / 2;
    return taskbarCenter <= monitorCenter ? TaskbarBoxEdge::Left : TaskbarBoxEdge::Right;
}

TaskbarBoxPlacement computeTaskbarBoxPlacement(const TaskbarBoxLayoutInput& input) noexcept {
    TaskbarBoxPlacement result{};
    if (!input.hasTaskbar || input.taskbarAutoHide || !input.primaryMonitor) return result;
    if (input.taskbar.empty()) return result;

    const TaskbarBoxRect tb = input.taskbar;
    if (!input.monitor.empty() &&
        tb.width() >= input.monitor.width() && tb.height() >= input.monitor.height()) {
        // Auto-hide taskbars can temporarily report a full-monitor rect.
        return result;
    }

    const TaskbarBoxRect tray = input.tray.intersects(tb) ? input.tray : TaskbarBoxRect{};
    const TaskbarBoxRect start = input.startButton.intersects(tb) ? input.startButton : TaskbarBoxRect{};
    const TaskbarBoxRect list = input.taskList.intersects(tb) ? input.taskList : TaskbarBoxRect{};

    const TaskbarBoxEdge edge = detectTaskbarBoxEdge(tb, input.monitor);
    const bool horizontal = edge == TaskbarBoxEdge::Top || edge == TaskbarBoxEdge::Bottom;

    const int margin = scaleDip(input.marginDip, input.dpi);
    const int gap = scaleDip(input.gapDip, input.dpi);
    const int shadow = scaleDip(input.shadowPadDip, input.dpi);
    const int pillInset = std::min(margin, scaleDip(4, input.dpi));
    const int innerLeft = tb.left + margin;
    const int innerTop = tb.top + margin;
    const int innerRight = tb.right - margin;
    const int innerBottom = tb.bottom - margin;
    const int pillTop = tb.top + pillInset;
    const int pillBottom = tb.bottom - pillInset;
    const int pillLeft = tb.left + pillInset;
    const int pillRight = tb.right - pillInset;
    if (innerRight <= innerLeft || innerBottom <= innerTop) return result;

    auto finish = [&](const TaskbarBoxRect& pill, bool compact) -> TaskbarBoxPlacement {
        TaskbarBoxPlacement placed{};
        placed.pillRect = pill;
        placed.windowRect = TaskbarBoxRect{
            pill.left - shadow,
            pill.top - shadow,
            pill.right + shadow,
            pill.bottom + shadow,
        };
        placed.visible = true;
        placed.compact = compact;
        return placed;
    };

    if (horizontal) {
        if (tb.height() < scaleDip(20, input.dpi)) return result;
        int usableRight = innerRight;
        if (!tray.empty()) usableRight = std::min(usableRight, tray.left - gap);
        const int availW = usableRight - innerLeft;
        if (availW < scaleDip(28, input.dpi)) return result;

        const int pillH = std::min(scaleDip(input.pillHeightDip, input.dpi), pillBottom - pillTop);
        if (pillH < scaleDip(18, input.dpi)) return result;

        int width = scaleDip(input.preferredWidthDip, input.dpi);
        bool compact = false;
        if (width > availW) {
            if (availW >= scaleDip(120, input.dpi)) {
                width = availW;
            } else {
                compact = true;
                width = std::min(scaleDip(40, input.dpi), availW);
            }
        }
        if (width < scaleDip(28, input.dpi)) return result;

        const int y = tb.top + (tb.height() - pillH) / 2;
        auto tryAt = [&](int x, bool avoidList, bool avoidStart) -> bool {
            const TaskbarBoxRect pill{x, y, x + width, y + pillH};
            if (pill.left < innerLeft || pill.right > usableRight) return false;
            if (pill.top < pillTop || pill.bottom > pillBottom) return false;
            if (!tray.empty() && overlapsWithGap(pill, tray, gap)) return false;
            if (avoidStart && !start.empty() && overlapsWithGap(pill, start, gap)) return false;
            if (avoidList && !list.empty() && overlapsWithGap(pill, list, gap)) return false;
            result = finish(pill, compact);
            return true;
        };

        // Win10 / classic MSTaskListWClass stretches across the taskbar; only
        // treat a compact task list rect as an obstacle worth avoiding.
        const bool listIsCompact = !list.empty() && list.width() <= (tb.width() * 3) / 5;
        const TaskbarBoxRect group = unionRect(start, list);

        int candidates[8]{};
        int count = 0;
        auto addCandidate = [&](int x) {
            if (count < static_cast<int>(std::size(candidates))) candidates[count++] = x;
        };

        if (input.centered) {
            if (!group.empty()) {
                addCandidate(group.left - gap - width);   // 居中图标区左侧空闲区
                addCandidate(group.right + gap);          // 居中图标区右侧空闲区
            }
            addCandidate(usableRight - width);            // 系统托盘左侧安全回退
            addCandidate(innerLeft + (availW - width) / 2);
            addCandidate(innerLeft);
        } else {
            if (!list.empty() && listIsCompact) {
                addCandidate(list.left - gap - width);    // 任务列表左侧
                addCandidate(list.right + gap);
            }
            if (list.empty() && !start.empty()) {
                addCandidate(start.right + gap);
            }
            addCandidate(usableRight - width);            // 经典任务栏右侧空闲区（避开托盘）
            if (!group.empty()) {
                addCandidate(group.left - gap - width);
            }
            addCandidate(innerLeft);
            addCandidate(innerLeft + (availW - width) / 2);
        }

        // A full-width MSTaskListWClass (classic Win10) is a container, not a
        // tight icon group; only avoid a compact task-list rect.
        const bool avoidList = listIsCompact;
        for (int i = 0; i < count; ++i) {
            if (tryAt(candidates[i], avoidList, true)) return result;
        }
        return result;
    }

    // Vertical taskbar (left / right): compact icon-only pill centered in the
    // taskbar thickness, placed below Start or above the tray.
    if (tb.width() < scaleDip(20, input.dpi)) return result;
    const int pillW = std::min(scaleDip(40, input.dpi), pillRight - pillLeft);
    if (pillW < scaleDip(24, input.dpi)) return result;
    const int pillH = std::min(scaleDip(input.pillHeightDip, input.dpi), pillBottom - pillTop);
    if (pillH < scaleDip(18, input.dpi)) return result;

    int usableBottom = innerBottom;
    if (!tray.empty()) usableBottom = std::min(usableBottom, tray.top - gap);
    if (usableBottom - pillTop < pillH) return result;

    const int x = tb.left + (tb.width() - pillW) / 2;
    auto tryAtY = [&](int y) -> bool {
        const TaskbarBoxRect pill{x, y, x + pillW, y + pillH};
        if (pill.top < pillTop || pill.bottom > usableBottom) return false;
        if (pill.left < pillLeft || pill.right > pillRight) return false;
        if (!tray.empty() && overlapsWithGap(pill, tray, gap)) return false;
        if (!start.empty() && overlapsWithGap(pill, start, gap)) return false;
        result = finish(pill, true);
        return true;
    };

    int candidates[4]{};
    int count = 0;
    auto addCandidate = [&](int y) {
        if (count < static_cast<int>(std::size(candidates))) candidates[count++] = y;
    };
    if (!start.empty()) addCandidate(start.bottom + gap);
    if (!list.empty() && list.height() <= (tb.height() * 3) / 4) {
        addCandidate(list.bottom + gap);
    }
    addCandidate(usableBottom - pillH);
    addCandidate(pillTop + (usableBottom - pillTop - pillH) / 2);
    for (int i = 0; i < count; ++i) {
        if (tryAtY(candidates[i])) return result;
    }
    return result;
}

// ─────────────────────────────────────────────────────────────────────────────
// TaskbarSearchBox
// ─────────────────────────────────────────────────────────────────────────────

TaskbarSearchBox& TaskbarSearchBox::instance() {
    static TaskbarSearchBox box;
    return box;
}

TaskbarSearchBox::TaskbarSearchBox() = default;
TaskbarSearchBox::~TaskbarSearchBox() = default;

bool TaskbarSearchBox::ensureWindowClass() {
    static std::once_flag once;
    static bool registered = false;
    std::call_once(once, []() {
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.style = CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = &TaskbarSearchBox::windowProc;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.hCursor = LoadCursorW(nullptr, IDC_HAND);
        wc.lpszClassName = kTaskbarBoxClass;
        registered = RegisterClassExW(&wc) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
    });
    return registered;
}

bool TaskbarSearchBox::start(HWND owner, ActivateCallback onActivate) {
    m_owner = owner;
    m_onActivate = std::move(onActivate);
    if (m_hwnd && IsWindow(m_hwnd)) {
        reposition();
        return true;
    }
    if (!ensureGdiplus()) {
        LOG_WARN("任务栏搜索框启动失败: GDI+ 初始化失败");
        return false;
    }
    if (!ensureWindowClass()) {
        LOG_WARN("任务栏搜索框启动失败: 注册窗口类失败");
        return false;
    }

    m_taskbarCreatedMsg = RegisterWindowMessageW(L"TaskbarCreated");
    const DWORD exStyle = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED;
    HWND hwnd = CreateWindowExW(
        exStyle, kTaskbarBoxClass, kTaskbarBoxTitle, WS_POPUP,
        0, 0, 1, 1, nullptr, nullptr, GetModuleHandleW(nullptr), this);
    if (!hwnd) {
        LOG_WARN("任务栏搜索框启动失败: CreateWindowExW error={}", GetLastError());
        return false;
    }

    m_hwnd = hwnd;
    m_showing = false;
    m_repositionTickCount = 0;
    reloadSystemSettings();
    SetTimer(m_hwnd, kTimerReposition, kRepositionIntervalMs, nullptr);
    if (m_enabled) {
        reposition();
    }
    return true;
}

void TaskbarSearchBox::stop() {
    if (m_hwnd) {
        HWND hwnd = m_hwnd;
        KillTimer(hwnd, kTimerReposition);
        KillTimer(hwnd, kTimerAnimation);
        if (GetCapture() == hwnd) {
            ReleaseCapture();
        }
        ShowWindow(hwnd, SW_HIDE);
        DestroyWindow(hwnd);
        m_hwnd = nullptr;
    }
    releaseSurface();
    m_onActivate = nullptr;
    m_owner = nullptr;
    m_showing = false;
    m_hovered = false;
    m_pressed = false;
    m_trackingMouse = false;
    m_animating = false;
    m_hoverT = 0.0f;
    m_pressT = 0.0f;
    m_windowRect = {};
    m_winWidth = 0;
    m_winHeight = 0;
    m_pillWidth = 0;
    m_pillHeight = 0;
    m_shadowPad = 0;
    m_compact = false;
    m_lightTheme = false;
    m_centeredTaskbar = false;
    m_centeredTaskbarAvailable = false;
    m_repositionTickCount = 0;
}

bool TaskbarSearchBox::isVisible() const noexcept {
    return m_hwnd && m_showing && IsWindowVisible(m_hwnd);
}

void TaskbarSearchBox::setEnabled(bool enabled) {
    m_enabled = enabled;
    if (!m_hwnd) return;
    if (!enabled) {
        hideWindow();
        return;
    }
    reposition();
}

bool TaskbarSearchBox::isEnabled() const noexcept {
    return m_enabled;
}

bool TaskbarSearchBox::readLightTheme() const {
    constexpr const wchar_t* kPersonalize =
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    DWORD value = 0;
    if (readRegistryDword(HKEY_CURRENT_USER, kPersonalize, L"SystemUsesLightTheme", value)) {
        return value != 0;
    }
    if (readRegistryDword(HKEY_CURRENT_USER, kPersonalize, L"AppsUseLightTheme", value)) {
        return value != 0;
    }
    return false;
}

bool TaskbarSearchBox::readCenteredTaskbar(bool& available) const {
    DWORD value = 0;
    constexpr const wchar_t* kAdvanced =
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";
    if (readRegistryDword(HKEY_CURRENT_USER, kAdvanced, L"TaskbarAl", value)) {
        available = true;
        return value != 0;
    }
    available = false;
    return false;
}

void TaskbarSearchBox::reloadSystemSettings() {
    const bool light = readLightTheme();
    bool centeredAvailable = false;
    const bool centered = readCenteredTaskbar(centeredAvailable);
    m_centeredTaskbar = centered;
    m_centeredTaskbarAvailable = centeredAvailable;
    if (light == m_lightTheme) return;
    m_lightTheme = light;
    if (m_showing) {
        (void)renderAndPresent();
    }
}

void TaskbarSearchBox::reposition() {
    if (!m_hwnd) return;
    if (!m_enabled) {
        hideWindow();
        return;
    }

    HWND trayHwnd = FindWindowW(L"Shell_TrayWnd", nullptr);
    if (!trayHwnd || !IsWindowVisible(trayHwnd)) {
        hideWindow();
        return;
    }

    APPBARDATA abd{};
    abd.cbSize = sizeof(abd);
    const UINT_PTR state = SHAppBarMessage(ABM_GETSTATE, &abd);
    const bool autoHide = (state & ABS_AUTOHIDE) != 0;

    RECT tbRect{};
    if (!GetWindowRect(trayHwnd, &tbRect)) {
        hideWindow();
        return;
    }

    const HMONITOR monitor = MonitorFromWindow(trayHwnd, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    if (!monitor || !GetMonitorInfoW(monitor, &mi)) {
        hideWindow();
        return;
    }

    TaskbarBoxLayoutInput input{};
    input.taskbar = fromRect(tbRect);
    input.monitor = fromRect(mi.rcMonitor);
    input.workArea = fromRect(mi.rcWork);
    input.taskbarAutoHide = autoHide;
    input.hasTaskbar = true;
    input.primaryMonitor = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
    input.dpi = static_cast<int>(dpi::effectiveDpiForMonitor(monitor));
    input.startButton = probeChildRect(trayHwnd, L"Start");
    input.taskList = probeChildRect(trayHwnd, L"MSTaskListWClass");
    if (input.taskList.empty()) {
        input.taskList = probeChildRect(trayHwnd, L"MSTaskSwWClass");
    }
    input.tray = probeChildRect(trayHwnd, L"TrayNotifyWnd");

    input.centered = m_centeredTaskbar;
    if (!m_centeredTaskbarAvailable) {
        const TaskbarBoxRect probe = input.startButton.empty() ? input.taskList : input.startButton;
        if (!probe.empty() && !input.monitor.empty()) {
            const int probeCenter = probe.left + probe.width() / 2;
            const int monitorCenter = input.monitor.left + input.monitor.width() / 2;
            input.centered = std::abs(probeCenter - monitorCenter) < input.monitor.width() / 6;
        }
    }

    if (foregroundIsFullscreenApp(trayHwnd, input.monitor)) {
        hideWindow();
        return;
    }

    const TaskbarBoxPlacement placement = computeTaskbarBoxPlacement(input);
    if (!placement.visible) {
        hideWindow();
        return;
    }

    const int winW = placement.windowRect.width();
    const int winH = placement.windowRect.height();
    const bool geometryChanged =
        placement.windowRect.left != m_windowRect.left ||
        placement.windowRect.top != m_windowRect.top ||
        winW != m_winWidth ||
        winH != m_winHeight ||
        placement.compact != m_compact ||
        placement.pillRect.width() != m_pillWidth ||
        placement.pillRect.height() != m_pillHeight ||
        input.dpi != m_dpi;

    m_windowRect = placement.windowRect;
    m_winWidth = winW;
    m_winHeight = winH;
    m_pillWidth = placement.pillRect.width();
    m_pillHeight = placement.pillRect.height();
    m_compact = placement.compact;
    m_shadowPad = std::max(0, (winW - m_pillWidth) / 2);
    m_dpi = input.dpi;

    if (geometryChanged || !m_showing) {
        if (!renderAndPresent()) {
            hideWindow();
            return;
        }
        if (!m_showing) {
            ShowWindow(m_hwnd, SW_SHOWNOACTIVATE);
            m_showing = true;
        }
        SetWindowPos(
            m_hwnd, HWND_TOPMOST, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

void TaskbarSearchBox::hideWindow() {
    if (m_hwnd && m_showing) {
        ShowWindow(m_hwnd, SW_HIDE);
    }
    m_showing = false;
    m_hovered = false;
    m_pressed = false;
    m_trackingMouse = false;
    m_hoverT = 0.0f;
    m_pressT = 0.0f;
    stopAnimation();
}

void TaskbarSearchBox::startAnimation() {
    if (!m_hwnd || !m_showing || m_animating) return;
    m_animating = true;
    SetTimer(m_hwnd, kTimerAnimation, kAnimationIntervalMs, nullptr);
}

void TaskbarSearchBox::stopAnimation() {
    if (m_hwnd) {
        KillTimer(m_hwnd, kTimerAnimation);
    }
    m_animating = false;
}

void TaskbarSearchBox::updateAnimation() {
    const float targetHover = m_hovered ? 1.0f : 0.0f;
    const float targetPress = m_pressed ? 1.0f : 0.0f;
    constexpr float kHoverStep = 0.22f;
    constexpr float kPressStep = 0.34f;
    auto approach = [](float current, float target, float step) -> float {
        if (current < target) return std::min(target, current + step);
        if (current > target) return std::max(target, current - step);
        return target;
    };
    m_hoverT = approach(m_hoverT, targetHover, kHoverStep);
    m_pressT = approach(m_pressT, targetPress, kPressStep);
    if (m_hoverT == targetHover && m_pressT == targetPress) {
        stopAnimation();
    }
    if (m_showing) {
        (void)renderAndPresent();
    }
}

void TaskbarSearchBox::handleTimer(UINT_PTR timerId) {
    if (timerId == kTimerAnimation) {
        updateAnimation();
    } else if (timerId == kTimerReposition) {
        ++m_repositionTickCount;
        if ((m_repositionTickCount % kRegistryRefreshEveryTicks) == 0u) {
            reloadSystemSettings();
        }
        reposition();
    }
}

void TaskbarSearchBox::handleMouseMove() {
    if (!m_trackingMouse && m_hwnd) {
        TRACKMOUSEEVENT tme{};
        tme.cbSize = sizeof(tme);
        tme.dwFlags = TME_LEAVE;
        tme.hwndTrack = m_hwnd;
        m_trackingMouse = TrackMouseEvent(&tme) != FALSE;
    }
    if (!m_hovered) {
        m_hovered = true;
        startAnimation();
    }
    SetCursor(LoadCursorW(nullptr, IDC_HAND));
}

void TaskbarSearchBox::handleMouseLeave() {
    m_trackingMouse = false;
    if (m_hovered) {
        m_hovered = false;
        startAnimation();
    }
}

void TaskbarSearchBox::handleLeftButtonDown() {
    m_pressed = true;
    if (m_hwnd) {
        SetCapture(m_hwnd);
    }
    startAnimation();
}

void TaskbarSearchBox::handleLeftButtonUp() {
    if (!m_pressed) return;
    m_pressed = false;
    bool inside = false;
    if (m_hwnd) {
        POINT pt{};
        GetCursorPos(&pt);
        RECT rc{};
        if (GetWindowRect(m_hwnd, &rc)) {
            inside = pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom;
        }
        if (GetCapture() == m_hwnd) {
            ReleaseCapture();
        }
    }
    m_hovered = inside;
    startAnimation();
    if (inside) {
        triggerActivate();
    }
}

void TaskbarSearchBox::triggerActivate() {
    auto callback = m_onActivate;
    if (!callback) return;
    try {
        callback();
    } catch (const std::exception& e) {
        LOG_WARN("任务栏搜索框回调异常: {}", e.what());
    } catch (...) {
        LOG_WARN("任务栏搜索框回调异常");
    }
}

bool TaskbarSearchBox::ensureSurface(int width, int height) {
    if (width <= 0 || height <= 0) return false;
    if (m_memDC && m_surfaceW == width && m_surfaceH == height) return true;
    releaseSurface();

    HDC screen = GetDC(nullptr);
    if (!screen) return false;
    m_memDC = CreateCompatibleDC(screen);
    ReleaseDC(nullptr, screen);
    if (!m_memDC) return false;

    BITMAPINFO bmi{};
    bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height;  // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    void* bits = nullptr;
    m_dib = CreateDIBSection(m_memDC, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (!m_dib || !bits) {
        releaseSurface();
        return false;
    }
    m_bits = bits;
    m_oldBitmap = SelectObject(m_memDC, m_dib);
    m_surfaceW = width;
    m_surfaceH = height;
    return true;
}

void TaskbarSearchBox::releaseSurface() {
    if (m_memDC && m_oldBitmap) {
        SelectObject(m_memDC, m_oldBitmap);
        m_oldBitmap = nullptr;
    }
    if (m_dib) {
        DeleteObject(m_dib);
        m_dib = nullptr;
    }
    if (m_memDC) {
        DeleteDC(m_memDC);
        m_memDC = nullptr;
    }
    m_bits = nullptr;
    m_surfaceW = 0;
    m_surfaceH = 0;
}

void TaskbarSearchBox::drawIntoSurface() {
    if (!m_bits || m_winWidth <= 0 || m_winHeight <= 0) return;

    Gdiplus::Bitmap bitmap(m_winWidth, m_winHeight, PixelFormat32bppPARGB);
    if (bitmap.GetLastStatus() != Gdiplus::Ok) return;
    Gdiplus::Graphics g(&bitmap);
    if (g.GetLastStatus() != Gdiplus::Ok) return;
    g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHighQuality);
    g.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
    g.Clear(Gdiplus::Color(0, 0, 0, 0));

    const float scale = static_cast<float>(m_dpi) / 96.0f;
    const float pad = static_cast<float>(m_shadowPad);
    const float pillW = static_cast<float>(m_pillWidth);
    const float pillH = static_cast<float>(m_pillHeight);
    if (pillW <= 0.0f || pillH <= 0.0f) return;
    const Gdiplus::RectF pill(pad, pad, pillW, pillH);
    const float radius = pillH * 0.5f;

    const float hover = m_hoverT;
    const float press = m_pressT;

    // Subtle layered shadow for depth.
    for (int i = 3; i >= 1; --i) {
        const float spread = static_cast<float>(i) * 1.0f * scale;
        const Gdiplus::RectF shadowRect(
            pill.X - spread,
            pill.Y - spread + 0.6f * scale,
            pill.Width + spread * 2.0f,
            pill.Height + spread * 2.0f);
        Gdiplus::GraphicsPath shadowPath;
        addRoundedRect(shadowPath, shadowRect, radius + spread);
        const int baseAlpha = m_lightTheme ? 12 : 18;
        const BYTE alpha = static_cast<BYTE>(baseAlpha * (4 - i));
        Gdiplus::SolidBrush shadowBrush(Gdiplus::Color(alpha, 0, 0, 0));
        g.FillPath(&shadowBrush, &shadowPath);
    }

    Gdiplus::Color bgBase = m_lightTheme
        ? Gdiplus::Color(228, 250, 251, 253)
        : Gdiplus::Color(225, 32, 34, 40);
    Gdiplus::Color bgHover = m_lightTheme
        ? Gdiplus::Color(248, 255, 255, 255)
        : Gdiplus::Color(242, 56, 60, 70);
    Gdiplus::Color bgPress = m_lightTheme
        ? Gdiplus::Color(250, 236, 238, 242)
        : Gdiplus::Color(248, 20, 22, 28);

    Gdiplus::Color borderBase = m_lightTheme
        ? Gdiplus::Color(26, 0, 0, 0)
        : Gdiplus::Color(38, 255, 255, 255);
    Gdiplus::Color borderHover = m_lightTheme
        ? Gdiplus::Color(46, 0, 0, 0)
        : Gdiplus::Color(72, 255, 255, 255);
    Gdiplus::Color borderPress = m_lightTheme
        ? Gdiplus::Color(40, 0, 0, 0)
        : Gdiplus::Color(48, 255, 255, 255);

    Gdiplus::Color fgBase = m_lightTheme
        ? Gdiplus::Color(155, 44, 48, 58)
        : Gdiplus::Color(165, 240, 243, 250);
    Gdiplus::Color fgHover = m_lightTheme
        ? Gdiplus::Color(225, 24, 28, 36)
        : Gdiplus::Color(235, 255, 255, 255);
    Gdiplus::Color fgPress = m_lightTheme
        ? Gdiplus::Color(200, 24, 28, 36)
        : Gdiplus::Color(210, 255, 255, 255);

    const Gdiplus::Color bg = blendColor(blendColor(bgBase, bgHover, hover), bgPress, press);
    const Gdiplus::Color border = blendColor(blendColor(borderBase, borderHover, hover), borderPress, press);
    const Gdiplus::Color fg = blendColor(blendColor(fgBase, fgHover, hover), fgPress, press);

    Gdiplus::GraphicsPath pillPath;
    addRoundedRect(pillPath, pill, radius);

    auto lift = [](BYTE channel) -> BYTE {
        return static_cast<BYTE>(std::min(255, static_cast<int>(channel) + 8));
    };
    const Gdiplus::Color bgTop(bg.GetA(), lift(bg.GetR()), lift(bg.GetG()), lift(bg.GetB()));
    Gdiplus::LinearGradientBrush bgBrush(
        Gdiplus::PointF(pill.X, pill.Y),
        Gdiplus::PointF(pill.X, pill.Y + pill.Height),
        bgTop, bg);
    g.FillPath(&bgBrush, &pillPath);

    Gdiplus::Pen borderPen(border, std::max(1.0f, 1.0f * scale));
    borderPen.SetAlignment(Gdiplus::PenAlignmentInset);
    g.DrawPath(&borderPen, &pillPath);

    // Magnifying glass icon.
    const float iconSize = 14.0f * scale;
    const float iconX = m_compact
        ? pill.X + (pill.Width - iconSize) * 0.5f
        : pill.X + 14.0f * scale;
    const float iconY = pill.Y + (pill.Height - iconSize) * 0.5f + 0.5f * press;
    const float ringSize = iconSize * 0.72f;
    const Gdiplus::RectF ring(iconX, iconY, ringSize, ringSize);
    Gdiplus::Pen iconPen(fg, std::max(1.2f, 1.6f * scale));
    iconPen.SetStartCap(Gdiplus::LineCapRound);
    iconPen.SetEndCap(Gdiplus::LineCapRound);
    g.DrawEllipse(&iconPen, ring);
    g.DrawLine(
        &iconPen,
        ring.X + ring.Width * 0.78f,
        ring.Y + ring.Height * 0.78f,
        iconX + iconSize,
        iconY + iconSize);

    if (!m_compact) {
        const float textLeft = iconX + iconSize + 8.0f * scale;
        const float textRight = pill.GetRight() - 14.0f * scale;
        const float avail = textRight - textLeft;
        if (avail > 24.0f * scale) {
            auto family = pickUiFontFamily();
            const Gdiplus::FontFamily* familyPtr =
                family ? family.get() : Gdiplus::FontFamily::GenericSansSerif();
            if (familyPtr) {
                Gdiplus::Font font(familyPtr, 13.0f * scale, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
                if (font.GetLastStatus() == Gdiplus::Ok) {
                    Gdiplus::StringFormat format;
                    format.SetAlignment(Gdiplus::StringAlignmentNear);
                    format.SetLineAlignment(Gdiplus::StringAlignmentCenter);
                    format.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);
                    format.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
                    const Gdiplus::RectF layout(textLeft, pill.Y + 0.5f * press, avail, pill.Height);
                    Gdiplus::RectF measured{};
                    const wchar_t* text = L"搜索 Qiankun";
                    g.MeasureString(text, -1, &font, layout, &format, &measured);
                    if (measured.Width > avail) {
                        text = L"搜索";
                        g.MeasureString(text, -1, &font, layout, &format, &measured);
                    }
                    if (measured.Width <= avail) {
                        Gdiplus::SolidBrush textBrush(fg);
                        g.DrawString(text, -1, &font, layout, &format, &textBrush);
                    }
                }
            }
        }
    }

    Gdiplus::Rect lockRect(0, 0, m_winWidth, m_winHeight);
    Gdiplus::BitmapData data{};
    if (bitmap.LockBits(&lockRect, Gdiplus::ImageLockModeRead, PixelFormat32bppPARGB, &data) != Gdiplus::Ok) {
        return;
    }
    const size_t rowBytes = static_cast<size_t>(m_winWidth) * 4u;
    for (int y = 0; y < m_winHeight; ++y) {
        std::memcpy(
            static_cast<BYTE*>(m_bits) + static_cast<size_t>(y) * rowBytes,
            static_cast<const BYTE*>(data.Scan0) + static_cast<size_t>(y) * static_cast<size_t>(data.Stride),
            rowBytes);
    }
    bitmap.UnlockBits(&data);
}

bool TaskbarSearchBox::present() {
    if (!m_hwnd || !m_memDC) return false;
    HDC screen = GetDC(nullptr);
    if (!screen) return false;
    POINT dst{m_windowRect.left, m_windowRect.top};
    SIZE size{m_winWidth, m_winHeight};
    POINT src{0, 0};
    BLENDFUNCTION blend{AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    const BOOL ok = UpdateLayeredWindow(
        m_hwnd, screen, &dst, &size, m_memDC, &src, 0, &blend, ULW_ALPHA);
    ReleaseDC(nullptr, screen);
    return ok != FALSE;
}

bool TaskbarSearchBox::renderAndPresent() {
    if (!m_hwnd || m_winWidth <= 0 || m_winHeight <= 0) return false;
    if (!ensureSurface(m_winWidth, m_winHeight)) return false;
    drawIntoSurface();
    return present();
}

LRESULT CALLBACK TaskbarSearchBox::windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lParam);
        auto* self = cs ? static_cast<TaskbarSearchBox*>(cs->lpCreateParams) : nullptr;
        if (self) {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
            self->m_hwnd = hwnd;
        }
        return TRUE;
    }

    auto* self = reinterpret_cast<TaskbarSearchBox*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (!self) {
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    try {
        switch (msg) {
            case WM_TIMER:
                self->handleTimer(static_cast<UINT_PTR>(wParam));
                return 0;
            case WM_MOUSEMOVE:
                self->handleMouseMove();
                return 0;
            case WM_MOUSELEAVE:
                self->handleMouseLeave();
                return 0;
            case kTaskbarBoxTestActivateMsg: {
                static const bool allowTestActivation =
                    (GetEnvironmentVariableW(L"TOOLS3000_ALLOW_INJECTED_KEYBOARD", nullptr, 0) > 0);
                if (allowTestActivation) {
                    self->triggerActivate();
                }
                return 0;
            }
            case WM_LBUTTONDOWN:
                self->handleLeftButtonDown();
                return 0;
            case WM_LBUTTONUP:
                self->handleLeftButtonUp();
                return 0;
            case WM_CAPTURECHANGED:
                self->m_pressed = false;
                self->startAnimation();
                return 0;
            case WM_MOUSEACTIVATE:
                return MA_NOACTIVATE;
            case WM_NCHITTEST:
                return HTCLIENT;
            case WM_SETCURSOR:
                if (LOWORD(lParam) == HTCLIENT) {
                    SetCursor(LoadCursorW(nullptr, IDC_HAND));
                    return TRUE;
                }
                break;
            case WM_ERASEBKGND:
                return 1;
            case WM_PAINT: {
                PAINTSTRUCT ps{};
                BeginPaint(hwnd, &ps);
                EndPaint(hwnd, &ps);
                return 0;
            }
            case WM_DISPLAYCHANGE:
            case WM_DPICHANGED:
            case WM_SETTINGCHANGE:
            case WM_THEMECHANGED:
                self->reloadSystemSettings();
                self->reposition();
                return 0;
            case WM_NCDESTROY:
                self->m_hwnd = nullptr;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return DefWindowProcW(hwnd, msg, wParam, lParam);
            default:
                if (self->m_taskbarCreatedMsg != 0 && msg == self->m_taskbarCreatedMsg) {
                    LOG_INFO("任务栏搜索框检测到 TaskbarCreated，重新定位");
                    self->reloadSystemSettings();
                    self->reposition();
                    return 0;
                }
                break;
        }
    } catch (...) {
        // Never let exceptions cross the Win32 dispatch boundary.
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

}  // namespace tools3000::core::gpui
