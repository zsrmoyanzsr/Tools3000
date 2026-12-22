// SettingsWindow.cpp — 原生 Win32 设置窗口。不创建 WebView2。

#include "ui/SettingsWindow.h"
#include "ui/UiGlass.h"
#include "ui/UiTextDraw.h"
#include "../resource.h"
#include "clipboard/ClipboardManager.h"
#include "core/config/ConfigManager.h"
#include "core/ipc/MessageBridge.h"
#include "core/logger/Logger.h"
#include "core/stats/FeatureUsage.h"
#include "core/utils/DpiUtils.h"
#include "core/utils/ThemeUtils.h"
#include "core/utils/WinUtils.h"
#include "tray/TrayIcon.h"

#include <windowsx.h>
#include <dwmapi.h>
#include <uxtheme.h>
#include <nlohmann/json.hpp>

#include <algorithm>
#include <string>
#include <vector>

#pragma comment(lib, "dwmapi.lib")
#pragma comment(lib, "uxtheme.lib")

namespace tools3000::ui {
namespace {

constexpr const wchar_t* kSettingsClass = L"Tools3000_SettingsWindow";
constexpr int IDC_LANG = 1001;
constexpr int IDC_AUTOSTART = 1002;
constexpr int IDC_HIDETRAY = 1003;
constexpr int IDC_LOGLEVEL = 1004;
constexpr int IDC_QUIT = 1005;
constexpr int IDC_TRAYLEFT = 1006;
constexpr int IDC_NAV_GENERAL = 1010;
constexpr int IDC_NAV_CLIPBOARD = 1011;
constexpr int IDC_NAV_SEARCH = 1012;
constexpr int IDC_NAV_CAPTURE = 1013;
constexpr int IDC_CLIP_ENABLED = 1101;
constexpr int IDC_CLIP_IMAGES = 1102;
constexpr int IDC_CLIP_FILES = 1103;
constexpr int IDC_CLIP_AUTOPASTE = 1104;
constexpr int IDC_CLIP_SINGLE = 1105;
constexpr int IDC_CLIP_HIDEPASTE = 1106;
constexpr int IDC_CLIP_HIDEBLUR = 1107;
constexpr int IDC_CLIP_MAXITEMS = 1108;
constexpr int IDC_CLIP_MAXDAYS = 1109;
constexpr int IDC_CLIP_HOTKEY = 1110;
constexpr int IDC_SEARCH_CATEGORY = 1201;
constexpr int IDC_SEARCH_HOTKEY = 1202;
constexpr int IDC_SEARCH_PINYIN = 1203;
constexpr int IDC_SEARCH_HIDEBLUR = 1204;
constexpr int IDC_SHOT_HOTKEY = 1301;
constexpr int IDC_SHOT_COPY = 1302;
constexpr int IDC_SHOT_SAVE = 1303;
constexpr int IDC_SHOT_CURSOR = 1304;
constexpr int IDC_SHOT_DETECT = 1305;

constexpr COLORREF kBg = UiGlassTokens::Bg;
constexpr COLORREF kSidebar = UiGlassTokens::Sidebar;
constexpr COLORREF kCard = UiGlassTokens::Tile;
constexpr COLORREF kText = UiGlassTokens::Text;
constexpr COLORREF kMuted = UiGlassTokens::Muted;
constexpr COLORREF kEditBg = UiGlassTokens::Field;
constexpr COLORREF kAccent = UiGlassTokens::Accent;

int scale(int value, int dpi) {
    return MulDiv(value, dpi, 96);
}

HFONT createUiFont(int px, int weight) {
    HFONT font = CreateFontW(-px, 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                             OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                             DEFAULT_PITCH, L"HarmonyOS Sans SC");
    if (!font) return nullptr;
    HDC dc = GetDC(nullptr);
    HGDIOBJ old = SelectObject(dc, font);
    wchar_t face[LF_FACESIZE]{};
    GetTextFaceW(dc, LF_FACESIZE, face);
    SelectObject(dc, old);
    ReleaseDC(nullptr, dc);
    if (_wcsicmp(face, L"HarmonyOS Sans SC") != 0) {
        DeleteObject(font);
        font = CreateFontW(-px, 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                           OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                           DEFAULT_PITCH, L"Microsoft YaHei UI");
    }
    return font;
}

std::wstring windowText(HWND hwnd) {
    if (!hwnd) return {};
    const int len = GetWindowTextLengthW(hwnd);
    if (len <= 0) return {};
    std::wstring text(static_cast<size_t>(len) + 1, L'\0');
    GetWindowTextW(hwnd, text.data(), len + 1);
    text.resize(static_cast<size_t>(len));
    return text;
}

int parseIntEdit(HWND hwnd, int fallback) {
    const std::wstring text = windowText(hwnd);
    if (text.empty()) return fallback;
    try {
        return std::stoi(text);
    } catch (...) {
        return fallback;
    }
}

void setCheck(HWND hwnd, bool on) {
    if (hwnd) SendMessageW(hwnd, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
}

bool isChecked(HWND hwnd) {
    return hwnd && SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED;
}

void showGroup(const std::vector<HWND>& group, bool show) {
    for (HWND hwnd : group) {
        if (hwnd) ShowWindow(hwnd, show ? SW_SHOW : SW_HIDE);
    }
}

void drawSettingsText(HDC dc, const RECT& bounds, const wchar_t* text, HFONT font, COLORREF color, bool center) {
    if (!dc || !text) return;
    int px = 15;
    if (font) {
        LOGFONTW lf{};
        if (GetObjectW(font, sizeof(lf), &lf) && lf.lfHeight != 0) {
            px = lf.lfHeight < 0 ? -lf.lfHeight : lf.lfHeight;
        }
    }
    uiText().draw(dc, bounds, text, px, color, false, true, center);
}

LRESULT CALLBACK settingsStaticProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    WNDPROC prev = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(hwnd, &ps);
        RECT rc{};
        GetClientRect(hwnd, &rc);
        RECT wr{};
        GetWindowRect(hwnd, &wr);
        POINT pt{wr.left, wr.top};
        HWND parent = GetParent(hwnd);
        if (parent) ScreenToClient(parent, &pt);
        const int dpi = parent ? static_cast<int>(GetDpiForWindow(parent)) : 96;
        const int side = MulDiv(164, dpi > 0 ? dpi : 96, 96);
        RECT parentRc{};
        if (parent) GetClientRect(parent, &parentRc);
        COLORREF surface = kCard;
        if (pt.x < side) surface = kSidebar;
        else if (parent && pt.y > parentRc.bottom - MulDiv(88, dpi > 0 ? dpi : 96, 96)) surface = kBg;
        HBRUSH bg = CreateSolidBrush(surface);
        FillRect(dc, &rc, bg);
        DeleteObject(bg);
        wchar_t text[512]{};
        GetWindowTextW(hwnd, text, 512);
        HFONT font = reinterpret_cast<HFONT>(SendMessageW(hwnd, WM_GETFONT, 0, 0));
        const bool muted = rc.bottom - rc.top > 40;
        if (muted && pt.x >= side) {
            HBRUSH hintBg = CreateSolidBrush(kBg);
            FillRect(dc, &rc, hintBg);
            DeleteObject(hintBg);
        }
        if (muted) {
            int px = 15;
            if (font) {
                LOGFONTW lf{};
                if (GetObjectW(font, sizeof(lf), &lf) && lf.lfHeight != 0) {
                    px = lf.lfHeight < 0 ? -lf.lfHeight : lf.lfHeight;
                }
            }
            uiText().drawWrapped(dc, rc, text, px, kMuted);
        } else {
            drawSettingsText(dc, rc, text, font, kText, false);
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    if (msg == WM_ERASEBKGND) return 1;
    if (prev) return CallWindowProcW(prev, hwnd, msg, wParam, lParam);
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

void subclassStatic(HWND hwnd) {
    if (!hwnd) return;
    WNDPROC prev = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(
        hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&settingsStaticProc)));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(prev));
}

LRESULT CALLBACK settingsCheckProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    WNDPROC prev = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(hwnd, &ps);
        RECT rc{};
        GetClientRect(hwnd, &rc);
        HBRUSH bg = CreateSolidBrush(kCard);
        FillRect(dc, &rc, bg);
        DeleteObject(bg);
        const bool on = SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED;
        const int dpi = static_cast<int>(GetDpiForWindow(hwnd));
        const int trackW = MulDiv(38, dpi > 0 ? dpi : 96, 96);
        const int trackH = MulDiv(22, dpi > 0 ? dpi : 96, 96);
        const int top = rc.top + ((rc.bottom - rc.top) - trackH) / 2;
        RECT track{rc.left + 1, top, rc.left + 1 + trackW, top + trackH};
        uiGlass().begin(dc, rc);
        uiGlass().glass(track, static_cast<float>(trackH) * 0.5f,
                        on ? kAccent : RGB(68, 68, 74), on);
        const int knob = trackH - 4;
        const int knobX = on ? track.right - knob - 2 : track.left + 2;
        const int knobY = track.top + 2;
        RECT knobRc{knobX, knobY, knobX + knob, knobY + knob};
        uiGlass().glass(knobRc, static_cast<float>(knob) * 0.5f, RGB(255, 255, 255), true);
        uiGlass().end();
        wchar_t text[256]{};
        GetWindowTextW(hwnd, text, 256);
        HFONT font = reinterpret_cast<HFONT>(SendMessageW(hwnd, WM_GETFONT, 0, 0));
        RECT label{rc.left + trackW + 12, rc.top, rc.right, rc.bottom};
        drawSettingsText(dc, label, text, font, kText, false);
        EndPaint(hwnd, &ps);
        return 0;
    }
    if (msg == WM_ERASEBKGND) return 1;
    const LRESULT result = prev ? CallWindowProcW(prev, hwnd, msg, wParam, lParam)
                                : DefWindowProcW(hwnd, msg, wParam, lParam);
    if (msg == BM_SETCHECK || msg == WM_LBUTTONUP || msg == WM_KEYUP) {
        InvalidateRect(hwnd, nullptr, FALSE);
    }
    return result;
}

void subclassCheck(HWND hwnd) {
    if (!hwnd) return;
    WNDPROC prev = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(
        hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&settingsCheckProc)));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(prev));
}

LRESULT CALLBACK settingsEditProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    WNDPROC prev = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    const LRESULT result = prev ? CallWindowProcW(prev, hwnd, msg, wParam, lParam)
                                : DefWindowProcW(hwnd, msg, wParam, lParam);
    if (msg == WM_NCPAINT || msg == WM_PAINT || msg == WM_SETFOCUS || msg == WM_KILLFOCUS) {
        HDC dc = GetWindowDC(hwnd);
        if (dc) {
            RECT rc{};
            GetWindowRect(hwnd, &rc);
            OffsetRect(&rc, -rc.left, -rc.top);
            const bool focus = GetFocus() == hwnd;
            uiGlass().begin(dc, rc);
            uiGlass().strokeRound(rc, 7.0f, focus ? kAccent : RGB(255, 255, 255),
                                  focus ? 1.25f : 1.0f, focus ? 0.90f : 0.14f);
            uiGlass().end();
            ReleaseDC(hwnd, dc);
        }
    }
    return result;
}

LRESULT CALLBACK settingsComboProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    WNDPROC prev = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(hwnd, &ps);
        RECT rc{};
        GetClientRect(hwnd, &rc);
        uiGlass().begin(dc, rc);
        uiGlass().fill(rc, kCard);
        uiGlass().field(rc, 7.0f);
        uiGlass().chevronDown(rc.right - 14, (rc.top + rc.bottom) / 2, kMuted);
        uiGlass().end();
        wchar_t text[128]{};
        const LRESULT sel = SendMessageW(hwnd, CB_GETCURSEL, 0, 0);
        if (sel >= 0) SendMessageW(hwnd, CB_GETLBTEXT, static_cast<WPARAM>(sel), reinterpret_cast<LPARAM>(text));
        HFONT font = reinterpret_cast<HFONT>(SendMessageW(hwnd, WM_GETFONT, 0, 0));
        RECT textRc{rc.left + 10, rc.top, rc.right - 26, rc.bottom};
        drawSettingsText(dc, textRc, text, font, kText, false);
        EndPaint(hwnd, &ps);
        return 0;
    }
    if (msg == WM_ERASEBKGND) return 1;
    return prev ? CallWindowProcW(prev, hwnd, msg, wParam, lParam)
                : DefWindowProcW(hwnd, msg, wParam, lParam);
}

void subclassCombo(HWND hwnd) {
    if (!hwnd) return;
    WNDPROC prev = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(
        hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&settingsComboProc)));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(prev));
}

void subclassEdit(HWND hwnd) {
    if (!hwnd) return;
    WNDPROC prev = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(
        hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&settingsEditProc)));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(prev));
    SendMessageW(hwnd, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(10, 8));
}

}  // namespace

SettingsWindow& SettingsWindow::instance() {
    static SettingsWindow inst;
    return inst;
}

bool SettingsWindow::preferChinese() const {
    return tools3000::core::isUiLanguageChinese();
}

int SettingsWindow::dpi() const {
    if (m_hwnd) {
        const UINT value = GetDpiForWindow(m_hwnd);
        if (value != 0) return static_cast<int>(value);
    }
    return 96;
}

void SettingsWindow::show(HINSTANCE hInstance) {
    tools3000::core::FeatureUsage::note("settings.open");
    if (hInstance) m_hInstance = hInstance;
    else if (!m_hInstance) m_hInstance = GetModuleHandleW(nullptr);

    if (!m_hwnd || !IsWindow(m_hwnd)) {
        if (!createWindow(m_hInstance)) {
            LOG_ERROR("创建设置窗口失败");
            return;
        }
    }

    refreshLabels();
    loadFromConfig();
    showTab(m_tab);
    if (IsIconic(m_hwnd)) ShowWindow(m_hwnd, SW_RESTORE);
    else ShowWindow(m_hwnd, SW_SHOW);
    (void)tools3000::core::WinUtils::activateWindowForeground(m_hwnd);
    SetForegroundWindow(m_hwnd);
    m_visible = true;
    LOG_INFO("原生设置窗口已显示");
}

void SettingsWindow::preload(HINSTANCE hInstance) {
    if (hInstance) m_hInstance = hInstance;
    else if (!m_hInstance) m_hInstance = GetModuleHandleW(nullptr);
}

void SettingsWindow::hide() {
    if (!m_hwnd || !IsWindow(m_hwnd)) return;
    if (!m_visible && !IsWindowVisible(m_hwnd)) return;
    persistGeometry();
    ShowWindow(m_hwnd, SW_HIDE);
    m_visible = false;
}

bool SettingsWindow::isVisible() const {
    return m_visible && m_hwnd && IsWindowVisible(m_hwnd);
}

void SettingsWindow::destroy() {
    if (m_hwnd && IsWindow(m_hwnd)) {
        DestroyWindow(m_hwnd);
    }
    m_hwnd = nullptr;
    m_visible = false;
    if (m_font) { DeleteObject(m_font); m_font = nullptr; }
    if (m_titleFont) { DeleteObject(m_titleFont); m_titleFont = nullptr; }
    if (m_bgBrush) { DeleteObject(m_bgBrush); m_bgBrush = nullptr; }
    if (m_editBrush) { DeleteObject(m_editBrush); m_editBrush = nullptr; }
    m_fontDpi = 0;
}

void SettingsWindow::applyPersistedPlacementIfAny() {
    auto& cfg = tools3000::core::ConfigManager::instance();
    if (!cfg.has("/ui/settingsWindow/width") || !cfg.has("/ui/settingsWindow/height")) {
        return;
    }
    const int savedX = cfg.get<int>("/ui/settingsWindow/x", 0);
    const int savedY = cfg.get<int>("/ui/settingsWindow/y", 0);
    const int savedW = cfg.get<int>("/ui/settingsWindow/width", 860);
    const int savedH = cfg.get<int>("/ui/settingsWindow/height", 640);
    m_config.posX = savedX;
    m_config.posY = savedY;
    m_config.width = (std::max)(720, savedW);
    m_config.height = (std::max)(520, savedH);
    m_config.hasCustomPlacement = true;
    m_config.startCentered = false;
}

void SettingsWindow::persistGeometry() {
    if (!m_hwnd || !IsWindow(m_hwnd) || IsIconic(m_hwnd)) return;
    RECT rc{};
    if (!GetWindowRect(m_hwnd, &rc)) return;
    const int width = rc.right - rc.left;
    const int height = rc.bottom - rc.top;
    if (width <= 0 || height <= 0) return;
    m_config.posX = rc.left;
    m_config.posY = rc.top;
    m_config.width = width;
    m_config.height = height;
    m_config.hasCustomPlacement = true;
    tools3000::core::ConfigManager::instance().mergePatch({
        {"ui", {{"settingsWindow", {
            {"x", rc.left}, {"y", rc.top}, {"width", width}, {"height", height},
            {"dpi", static_cast<int>(tools3000::core::dpi::effectiveDpiForWindow(m_hwnd))}
        }}}}
    }, "/ui/settingsWindow");
}

bool SettingsWindow::createWindow(HINSTANCE hInstance) {
    if (!m_config.hasCustomPlacement) applyPersistedPlacementIfAny();

    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.style = CS_HREDRAW | CS_VREDRAW;
    wc.lpfnWndProc = windowProc;
    wc.hInstance = hInstance;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hbrBackground = nullptr;
    wc.lpszClassName = kSettingsClass;
    wc.hIcon = static_cast<HICON>(LoadImageW(hInstance, MAKEINTRESOURCEW(IDI_APP_ICON), IMAGE_ICON,
        0, 0, LR_DEFAULTSIZE | LR_SHARED));
    RegisterClassExW(&wc);

    const HMONITOR monitor = tools3000::core::dpi::activeMonitor();
    const RECT work = tools3000::core::dpi::workArea(monitor);
    const unsigned dpi = tools3000::core::dpi::effectiveDpiForMonitor(monitor);
    int width = scale(m_config.width > 0 ? m_config.width : 860, static_cast<int>(dpi));
    int height = scale(m_config.height > 0 ? m_config.height : 640, static_cast<int>(dpi));
    if (m_config.hasCustomPlacement && m_config.width >= 720) {
        width = m_config.width;
        height = m_config.height;
    }
    int x = work.left + ((work.right - work.left) - width) / 2;
    int y = work.top + ((work.bottom - work.top) - height) / 2;
    if (m_config.hasCustomPlacement) {
        x = m_config.posX;
        y = m_config.posY;
    }

    const bool zh = preferChinese();
    const bool elevated = tools3000::core::WinUtils::isCurrentProcessElevated();
    const wchar_t* title = zh
        ? (elevated ? L"Tools3000 设置 (管理员)" : L"Tools3000 设置")
        : (elevated ? L"Tools3000 Settings (Administrator)" : L"Tools3000 Settings");

    m_hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        kSettingsClass,
        title,
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        x, y, width, height,
        nullptr, nullptr, hInstance, this);
    if (!m_hwnd) return false;

    applyLiquidGlassChrome(m_hwnd);
    createControls();
    layoutControls();
    refreshLabels();
    loadFromConfig();
    showTab(0);
    return true;
}

void SettingsWindow::createControls() {
    const HINSTANCE inst = m_hInstance ? m_hInstance : GetModuleHandleW(nullptr);
    auto makeStatic = [&](HWND& slot) {
        slot = CreateWindowExW(0, L"STATIC", L"", WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, m_hwnd, nullptr, inst, nullptr);
    };
    auto makeCheck = [&](HWND& slot, int id) {
        slot = CreateWindowExW(0, L"BUTTON", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
                               0, 0, 0, 0, m_hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), inst, nullptr);
    };
    auto makeBtn = [&](HWND& slot, int id) {
        slot = CreateWindowExW(0, L"BUTTON", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
                               0, 0, 0, 0, m_hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), inst, nullptr);
    };
    auto makeCombo = [&](HWND& slot, int id) {
        slot = CreateWindowExW(0, L"COMBOBOX", L"",
                               WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED |
                                   CBS_HASSTRINGS | WS_VSCROLL,
                               0, 0, 0, 220, m_hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), inst, nullptr);
        if (slot) {
            SetWindowTheme(slot, L"", L"");
            SendMessageW(slot, CB_SETITEMHEIGHT, static_cast<WPARAM>(-1), 26);
            SendMessageW(slot, CB_SETITEMHEIGHT, 0, 24);
            subclassCombo(slot);
        }
    };
    auto makeEdit = [&](HWND& slot, int id) {
        slot = CreateWindowExW(0, L"EDIT", L"",
                               WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL,
                               0, 0, 0, 0, m_hwnd, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), inst, nullptr);
        if (slot) {
            SetWindowTheme(slot, L"DarkMode_Explorer", nullptr);
            subclassEdit(slot);
        }
    };

    makeStatic(m_title);
    makeBtn(m_navGeneral, IDC_NAV_GENERAL);
    makeBtn(m_navClipboard, IDC_NAV_CLIPBOARD);
    makeBtn(m_navSearch, IDC_NAV_SEARCH);
    makeBtn(m_navCapture, IDC_NAV_CAPTURE);

    makeStatic(m_langLabel);
    makeCombo(m_langCombo, IDC_LANG);
    makeCheck(m_autoStart, IDC_AUTOSTART);
    makeCheck(m_hideTray, IDC_HIDETRAY);
    makeStatic(m_trayLeftLabel);
    makeCombo(m_trayLeftCombo, IDC_TRAYLEFT);
    makeStatic(m_logLabel);
    makeCombo(m_logCombo, IDC_LOGLEVEL);
    makeBtn(m_quit, IDC_QUIT);
    makeStatic(m_hint);

    makeCheck(m_clipEnabled, IDC_CLIP_ENABLED);
    makeCheck(m_clipImages, IDC_CLIP_IMAGES);
    makeCheck(m_clipFiles, IDC_CLIP_FILES);
    makeCheck(m_clipAutoPaste, IDC_CLIP_AUTOPASTE);
    makeCheck(m_clipSingleClick, IDC_CLIP_SINGLE);
    makeCheck(m_clipHidePaste, IDC_CLIP_HIDEPASTE);
    makeCheck(m_clipHideBlur, IDC_CLIP_HIDEBLUR);
    makeStatic(m_clipMaxItemsLabel);
    makeEdit(m_clipMaxItems, IDC_CLIP_MAXITEMS);
    makeStatic(m_clipMaxDaysLabel);
    makeEdit(m_clipMaxDays, IDC_CLIP_MAXDAYS);
    makeStatic(m_clipHotkeyLabel);
    makeEdit(m_clipHotkey, IDC_CLIP_HOTKEY);

    makeStatic(m_searchCategoryLabel);
    makeCombo(m_searchCategory, IDC_SEARCH_CATEGORY);
    makeStatic(m_searchHotkeyLabel);
    makeEdit(m_searchHotkey, IDC_SEARCH_HOTKEY);
    makeCheck(m_searchPinyin, IDC_SEARCH_PINYIN);
    makeCheck(m_searchHideBlur, IDC_SEARCH_HIDEBLUR);
    makeStatic(m_searchHint);

    makeStatic(m_shotHotkeyLabel);
    makeEdit(m_shotHotkey, IDC_SHOT_HOTKEY);
    makeCheck(m_shotCopy, IDC_SHOT_COPY);
    makeCheck(m_shotSave, IDC_SHOT_SAVE);
    makeCheck(m_shotCursor, IDC_SHOT_CURSOR);
    makeCheck(m_shotDetect, IDC_SHOT_DETECT);
    makeStatic(m_shotHint);
    makeStatic(m_missing);

    for (HWND label : {m_title, m_langLabel, m_trayLeftLabel, m_logLabel, m_hint, m_clipMaxItemsLabel, m_clipMaxDaysLabel,
                       m_clipHotkeyLabel, m_searchCategoryLabel, m_searchHotkeyLabel, m_searchHint,
                       m_shotHotkeyLabel, m_shotHint, m_missing}) {
        subclassStatic(label);
    }
    for (HWND check : {m_autoStart, m_hideTray, m_clipEnabled, m_clipImages, m_clipFiles, m_clipAutoPaste,
                       m_clipSingleClick, m_clipHidePaste, m_clipHideBlur, m_searchPinyin, m_searchHideBlur,
                       m_shotCopy, m_shotSave, m_shotCursor, m_shotDetect}) {
        subclassCheck(check);
    }

    m_generalCtrls = {m_langLabel, m_langCombo, m_autoStart, m_hideTray, m_trayLeftLabel, m_trayLeftCombo,
                      m_logLabel, m_logCombo, m_quit, m_hint};
    m_clipboardCtrls = {m_clipEnabled, m_clipImages, m_clipFiles, m_clipAutoPaste, m_clipSingleClick,
                        m_clipHidePaste, m_clipHideBlur, m_clipMaxItemsLabel, m_clipMaxItems,
                        m_clipMaxDaysLabel, m_clipMaxDays, m_clipHotkeyLabel, m_clipHotkey};
    m_searchCtrls = {m_searchCategoryLabel, m_searchCategory, m_searchHotkeyLabel, m_searchHotkey,
                     m_searchPinyin, m_searchHideBlur, m_searchHint};
    m_captureCtrls = {m_shotHotkeyLabel, m_shotHotkey, m_shotCopy, m_shotSave, m_shotCursor, m_shotDetect, m_shotHint};
}

void SettingsWindow::layoutControls() {
    if (!m_hwnd) return;
    const int d = dpi();
    RECT rc{};
    GetClientRect(m_hwnd, &rc);
    const int side = scale(164, d);
    const int pad = scale(20, d);
    const int row = scale(26, d);
    const int fieldH = scale(28, d);
    const int contentX = side + pad;
    const int contentW = (std::max)(scale(280, d), static_cast<int>(rc.right) - contentX - pad);
    const int fieldW = (std::min)(scale(268, d), (std::max)(scale(160, d), contentW - scale(168, d)));
    const int fieldX = contentX + contentW - fieldW;

    if (!m_font || m_fontDpi != d) {
        if (m_font) DeleteObject(m_font);
        if (m_titleFont) DeleteObject(m_titleFont);
        m_font = createUiFont(scale(15, d), FW_NORMAL);
        m_titleFont = createUiFont(scale(20, d), FW_SEMIBOLD);
        m_fontDpi = d;
    }

    MoveWindow(m_title, scale(16, d), scale(16, d), side - scale(24, d), scale(30, d), TRUE);
    int navY = scale(58, d);
    for (HWND nav : {m_navGeneral, m_navClipboard, m_navSearch, m_navCapture}) {
        MoveWindow(nav, scale(10, d), navY, side - scale(20, d), scale(32, d), TRUE);
        navY += scale(36, d);
    }

    int y = pad;
    MoveWindow(m_langLabel, contentX, y + scale(1, d), scale(120, d), row, TRUE);
    MoveWindow(m_langCombo, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(36, d);
    MoveWindow(m_autoStart, contentX, y, contentW, row, TRUE);
    y += scale(30, d);
    MoveWindow(m_hideTray, contentX, y, contentW, row, TRUE);
    y += scale(36, d);
    MoveWindow(m_trayLeftLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_trayLeftCombo, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(36, d);
    MoveWindow(m_logLabel, contentX, y + scale(1, d), scale(120, d), row, TRUE);
    MoveWindow(m_logCombo, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(44, d);
    MoveWindow(m_quit, contentX, y, contentW, scale(32, d), TRUE);
    y += scale(44, d);
    MoveWindow(m_hint, contentX, y, contentW, scale(56, d), TRUE);

    y = pad;
    for (HWND check : {m_clipEnabled, m_clipImages, m_clipFiles, m_clipAutoPaste, m_clipSingleClick,
                       m_clipHidePaste, m_clipHideBlur}) {
        MoveWindow(check, contentX, y, contentW, row, TRUE);
        y += scale(30, d);
    }
    y += scale(10, d);
    MoveWindow(m_clipMaxItemsLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_clipMaxItems, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(34, d);
    MoveWindow(m_clipMaxDaysLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_clipMaxDays, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(34, d);
    MoveWindow(m_clipHotkeyLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_clipHotkey, fieldX, y, fieldW, fieldH, TRUE);

    y = pad;
    MoveWindow(m_searchCategoryLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_searchCategory, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(36, d);
    MoveWindow(m_searchHotkeyLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_searchHotkey, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(40, d);
    MoveWindow(m_searchPinyin, contentX, y, contentW, row, TRUE);
    y += scale(30, d);
    MoveWindow(m_searchHideBlur, contentX, y, contentW, row, TRUE);
    y += scale(42, d);
    MoveWindow(m_searchHint, contentX, y, contentW, scale(72, d), TRUE);

    y = pad;
    MoveWindow(m_shotHotkeyLabel, contentX, y + scale(1, d), scale(140, d), row, TRUE);
    MoveWindow(m_shotHotkey, fieldX, y, fieldW, fieldH, TRUE);
    y += scale(40, d);
    for (HWND check : {m_shotCopy, m_shotSave, m_shotCursor, m_shotDetect}) {
        MoveWindow(check, contentX, y, contentW, row, TRUE);
        y += scale(30, d);
    }
    y += scale(12, d);
    MoveWindow(m_shotHint, contentX, y, contentW, scale(56, d), TRUE);

    MoveWindow(m_missing, contentX, rc.bottom - scale(72, d), contentW, scale(56, d), TRUE);

    SendMessageW(m_title, WM_SETFONT, reinterpret_cast<WPARAM>(m_titleFont), TRUE);
    std::vector<HWND> all = {m_navGeneral, m_navClipboard, m_navSearch, m_navCapture, m_missing};
    all.insert(all.end(), m_generalCtrls.begin(), m_generalCtrls.end());
    all.insert(all.end(), m_clipboardCtrls.begin(), m_clipboardCtrls.end());
    all.insert(all.end(), m_searchCtrls.begin(), m_searchCtrls.end());
    all.insert(all.end(), m_captureCtrls.begin(), m_captureCtrls.end());
    for (HWND child : all) {
        if (child) SendMessageW(child, WM_SETFONT, reinterpret_cast<WPARAM>(m_font), TRUE);
    }
    InvalidateRect(m_hwnd, nullptr, FALSE);
}

void SettingsWindow::refreshLabels() {
    const bool zh = preferChinese();
    if (m_hwnd) {
        const bool elevated = tools3000::core::WinUtils::isCurrentProcessElevated();
        SetWindowTextW(m_hwnd, zh
            ? (elevated ? L"Tools3000 设置 (管理员)" : L"Tools3000 设置")
            : (elevated ? L"Tools3000 Settings (Administrator)" : L"Tools3000 Settings"));
    }
    SetWindowTextW(m_title, zh ? L"设置" : L"Settings");
    SetWindowTextW(m_navGeneral, zh ? L"常规" : L"General");
    SetWindowTextW(m_navClipboard, zh ? L"剪贴板" : L"Clipboard");
    SetWindowTextW(m_navSearch, zh ? L"搜索" : L"Search");
    SetWindowTextW(m_navCapture, zh ? L"截图" : L"Capture");
    invalidateNavButtons();
    SetWindowTextW(m_langLabel, zh ? L"语言" : L"Language");
    SetWindowTextW(m_autoStart, zh ? L"开机自动启动" : L"Start with Windows");
    SetWindowTextW(m_hideTray, zh ? L"隐藏托盘图标" : L"Hide tray icon");
    SetWindowTextW(m_trayLeftLabel, zh ? L"托盘左键" : L"Tray left click");
    SetWindowTextW(m_logLabel, zh ? L"日志级别" : L"Log level");
    SetWindowTextW(m_quit, zh ? L"退出 Tools3000" : L"Quit Tools3000");
    SetWindowTextW(m_hint, zh
        ? L"关闭本窗口只会隐藏，程序仍在运行。隐藏托盘后，可不带 --silent 再启动一次来打开设置。"
        : L"Closing this window only hides it. If the tray icon is hidden, launch again without --silent to open settings.");

    SetWindowTextW(m_clipEnabled, zh ? L"启用剪贴板历史" : L"Enable clipboard history");
    SetWindowTextW(m_clipImages, zh ? L"记录图片" : L"Capture images");
    SetWindowTextW(m_clipFiles, zh ? L"记录文件" : L"Capture files");
    SetWindowTextW(m_clipAutoPaste, zh ? L"选中后自动粘贴" : L"Paste automatically");
    SetWindowTextW(m_clipSingleClick, zh ? L"单击即粘贴" : L"Single-click paste");
    SetWindowTextW(m_clipHidePaste, zh ? L"粘贴后关闭窗口" : L"Hide after paste");
    SetWindowTextW(m_clipHideBlur, zh ? L"失焦后关闭窗口" : L"Hide when focus is lost");
    SetWindowTextW(m_clipMaxItemsLabel, zh ? L"最多保留条数" : L"Max items");
    SetWindowTextW(m_clipMaxDaysLabel, zh ? L"最多保留天数" : L"Max days");
    SetWindowTextW(m_clipHotkeyLabel, zh ? L"打开热键" : L"Open hotkey");

    SetWindowTextW(m_searchCategoryLabel, zh ? L"默认分类" : L"Default category");
    SetWindowTextW(m_searchHotkeyLabel, zh ? L"启动器热键" : L"Launcher hotkey");
    SetWindowTextW(m_searchPinyin, zh ? L"启用拼音搜索" : L"Enable pinyin search");
    SetWindowTextW(m_searchHideBlur, zh ? L"失焦后关闭启动器" : L"Hide launcher on blur");
    SetWindowTextW(m_searchHint, zh
        ? L"Alt+Space 仍打开原生启动器。文件请用 file: / f: / folder: / content: 或盘符路径，回车交给 Everything。Ctrl+Enter 同样打开 Everything。"
        : L"Alt+Space still opens the native launcher. File queries go to Everything via file:/f:/folder:/content: or drive paths. Ctrl+Enter also opens Everything.");

    SetWindowTextW(m_shotHotkeyLabel, zh ? L"截图热键" : L"Screenshot hotkey");
    SetWindowTextW(m_shotCopy, zh ? L"截图后复制到剪贴板" : L"Copy capture to clipboard");
    SetWindowTextW(m_shotSave, zh ? L"截图后保存文件" : L"Save capture to file");
    SetWindowTextW(m_shotCursor, zh ? L"截图包含鼠标" : L"Include cursor");
    SetWindowTextW(m_shotDetect, zh ? L"自动识别窗口" : L"Auto-detect windows");
    SetWindowTextW(m_shotHint, zh
        ? L"热键改完后按回车或点到别处生效。格式示例：Shift+Win+S"
        : L"Press Enter or leave the field to apply a hotkey. Example: Shift+Win+S");
    SetWindowTextW(m_missing, zh
        ? L"尚未放到本页：主题与强调色、快捷键总表、OCR、窗口管理、插件开关。鼠标手势已关闭且不会加载。"
        : L"Not on this page yet: theme, full hotkey list, OCR, window manager, plugins. Gestures stay unloaded.");

    const int langFlag = zh ? 1 : 0;
    if (m_labelsChinese == langFlag &&
        SendMessageW(m_langCombo, CB_GETCOUNT, 0, 0) > 0 &&
        SendMessageW(m_logCombo, CB_GETCOUNT, 0, 0) > 0 &&
        SendMessageW(m_trayLeftCombo, CB_GETCOUNT, 0, 0) > 0 &&
        SendMessageW(m_searchCategory, CB_GETCOUNT, 0, 0) > 0) {
        return;
    }
    m_labelsChinese = langFlag;

    const int langSel = static_cast<int>(SendMessageW(m_langCombo, CB_GETCURSEL, 0, 0));
    SendMessageW(m_langCombo, CB_RESETCONTENT, 0, 0);
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"跟随系统" : L"System"));
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"简体中文"));
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"繁體中文"));
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"English"));
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"日本語"));
    SendMessageW(m_langCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"한국어"));
    if (langSel >= 0) SendMessageW(m_langCombo, CB_SETCURSEL, langSel, 0);

    const int logSel = static_cast<int>(SendMessageW(m_logCombo, CB_GETCURSEL, 0, 0));
    SendMessageW(m_logCombo, CB_RESETCONTENT, 0, 0);
    SendMessageW(m_logCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"trace"));
    SendMessageW(m_logCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"debug"));
    SendMessageW(m_logCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"info"));
    SendMessageW(m_logCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"warn"));
    SendMessageW(m_logCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"error"));
    if (logSel >= 0) SendMessageW(m_logCombo, CB_SETCURSEL, logSel, 0);

    const int traySel = static_cast<int>(SendMessageW(m_trayLeftCombo, CB_GETCURSEL, 0, 0));
    SendMessageW(m_trayLeftCombo, CB_RESETCONTENT, 0, 0);
    SendMessageW(m_trayLeftCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"截图" : L"Screenshot"));
    SendMessageW(m_trayLeftCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"打开设置" : L"Open settings"));
    SendMessageW(m_trayLeftCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"打开菜单" : L"Open menu"));
    SendMessageW(m_trayLeftCombo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"双击打开设置" : L"Double-click settings"));
    if (traySel >= 0) SendMessageW(m_trayLeftCombo, CB_SETCURSEL, traySel, 0);

    const int catSel = static_cast<int>(SendMessageW(m_searchCategory, CB_GETCURSEL, 0, 0));
    SendMessageW(m_searchCategory, CB_RESETCONTENT, 0, 0);
    SendMessageW(m_searchCategory, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"应用" : L"Apps"));
    SendMessageW(m_searchCategory, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"全部" : L"All"));
    SendMessageW(m_searchCategory, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"书签" : L"Bookmarks"));
    SendMessageW(m_searchCategory, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(zh ? L"文件" : L"Files"));
    if (catSel >= 0) SendMessageW(m_searchCategory, CB_SETCURSEL, catSel, 0);
}

void SettingsWindow::invalidateNavButtons() {
    if (!m_hwnd) return;
    for (HWND nav : {m_navGeneral, m_navClipboard, m_navSearch, m_navCapture}) {
        if (nav) InvalidateRect(nav, nullptr, FALSE);
    }
}

void SettingsWindow::showTab(int tab) {
    m_tab = tab;
    showGroup(m_generalCtrls, tab == 0);
    showGroup(m_clipboardCtrls, tab == 1);
    showGroup(m_searchCtrls, tab == 2);
    showGroup(m_captureCtrls, tab == 3);
    if (m_hwnd) {
        InvalidateRect(m_hwnd, nullptr, FALSE);
        invalidateNavButtons();
    }
}

void SettingsWindow::loadFromConfig() {
    m_loading = true;
    auto& cfg = tools3000::core::ConfigManager::instance();
    const std::string lang = cfg.get<std::string>("/general/language", "auto");
    int langIndex = 0;
    if (lang == "zh-CN") langIndex = 1;
    else if (lang == "zh-TW" || lang == "zh-HK") langIndex = 2;
    else if (lang == "en-US") langIndex = 3;
    else if (lang == "ja-JP") langIndex = 4;
    else if (lang == "ko-KR") langIndex = 5;
    SendMessageW(m_langCombo, CB_SETCURSEL, langIndex, 0);

    bool autoStart = cfg.get<bool>("/general/autoStart", false);
    if (tools3000::core::MessageBridge::instance().hasHandler("autoStart.get")) {
        const auto got = tools3000::core::MessageBridge::instance().invokeHandler("autoStart.get");
        autoStart = got.value("enabled", autoStart);
    }
    setCheck(m_autoStart, autoStart);
    setCheck(m_hideTray, cfg.get<bool>("/general/hideTrayIcon", false));
    const std::string trayLeft = cfg.get<std::string>("/general/trayLeftClickAction", "screenshot");
    int trayIndex = 0;
    if (trayLeft == "open_settings") trayIndex = 1;
    else if (trayLeft == "open_menu") trayIndex = 2;
    else if (trayLeft == "double_click") trayIndex = 3;
    SendMessageW(m_trayLeftCombo, CB_SETCURSEL, trayIndex, 0);

    const std::string level = cfg.get<std::string>("/general/logLevel", "info");
    int logIndex = 2;
    if (level == "trace") logIndex = 0;
    else if (level == "debug") logIndex = 1;
    else if (level == "warn") logIndex = 3;
    else if (level == "error") logIndex = 4;
    SendMessageW(m_logCombo, CB_SETCURSEL, logIndex, 0);

    const auto clip = tools3000::clipboard::ClipboardManager::instance().getSettings();
    setCheck(m_clipEnabled, clip.enabled);
    setCheck(m_clipImages, clip.captureImages);
    setCheck(m_clipFiles, clip.captureFiles);
    setCheck(m_clipAutoPaste, clip.autoPaste);
    setCheck(m_clipSingleClick, clip.singleClickPaste);
    setCheck(m_clipHidePaste, clip.hideOnPaste);
    setCheck(m_clipHideBlur, clip.hideOnBlur);
    SetWindowTextW(m_clipMaxItems, std::to_wstring(clip.maxItems).c_str());
    SetWindowTextW(m_clipMaxDays, std::to_wstring(clip.maxDays).c_str());
    SetWindowTextW(m_clipHotkey, tools3000::core::WinUtils::utf8ToWstring(clip.hotkey).c_str());

    const std::string category = cfg.get<std::string>("/search/defaultCategory", "app");
    int catIndex = 0;
    if (category == "all") catIndex = 1;
    else if (category == "bookmark") catIndex = 2;
    else if (category == "file") catIndex = 3;
    SendMessageW(m_searchCategory, CB_SETCURSEL, catIndex, 0);
    SetWindowTextW(m_searchHotkey, tools3000::core::WinUtils::utf8ToWstring(
        cfg.get<std::string>("/hotkeys/Toggle Search", "Alt+Space")).c_str());
    setCheck(m_searchPinyin, cfg.get<bool>("/search/pinyinEnabled", true));
    setCheck(m_searchHideBlur, cfg.get<bool>("/search/hideOnBlur", true));

    SetWindowTextW(m_shotHotkey, tools3000::core::WinUtils::utf8ToWstring(
        cfg.get<std::string>("/hotkeys/Screenshot", "Shift+Win+S")).c_str());
    setCheck(m_shotCopy, cfg.get<bool>("/capture/copyToClipboard", true));
    setCheck(m_shotSave, cfg.get<bool>("/capture/saveToFile", true));
    setCheck(m_shotCursor, cfg.get<bool>("/capture/includeCursor", false));
    setCheck(m_shotDetect, cfg.get<bool>("/capture/autoDetectWindow", true));
    m_loading = false;
}

void SettingsWindow::applyLanguage() {
    if (m_loading) return;
    const int sel = static_cast<int>(SendMessageW(m_langCombo, CB_GETCURSEL, 0, 0));
    const char* value = "auto";
    if (sel == 1) value = "zh-CN";
    else if (sel == 2) value = "zh-TW";
    else if (sel == 3) value = "en-US";
    else if (sel == 4) value = "ja-JP";
    else if (sel == 5) value = "ko-KR";
    tools3000::core::MessageBridge::instance().invokeHandler(
        "general.updateSettings", {{"language", value}});
    refreshLabels();
    loadFromConfig();
}

void SettingsWindow::applyAutoStart(bool enabled) {
    if (m_loading) return;
    tools3000::core::MessageBridge::instance().invokeHandler(
        "general.updateSettings", {{"autoStart", enabled}});
    loadFromConfig();
}

void SettingsWindow::applyHideTray(bool hidden) {
    if (m_loading) return;
    tools3000::core::MessageBridge::instance().invokeHandler(
        "general.updateSettings", {{"hideTrayIcon", hidden}});
    tools3000::tray::TrayIcon::instance();
}

void SettingsWindow::applyTrayLeftClick() {
    if (m_loading) return;
    const int sel = static_cast<int>(SendMessageW(m_trayLeftCombo, CB_GETCURSEL, 0, 0));
    const char* value = "screenshot";
    if (sel == 1) value = "open_settings";
    else if (sel == 2) value = "open_menu";
    else if (sel == 3) value = "double_click";
    tools3000::core::MessageBridge::instance().invokeHandler(
        "general.updateSettings", {{"trayLeftClickAction", value}});
}

void SettingsWindow::applyLogLevel() {
    if (m_loading) return;
    const int sel = static_cast<int>(SendMessageW(m_logCombo, CB_GETCURSEL, 0, 0));
    const char* value = "info";
    if (sel == 0) value = "trace";
    else if (sel == 1) value = "debug";
    else if (sel == 3) value = "warn";
    else if (sel == 4) value = "error";
    tools3000::core::MessageBridge::instance().invokeHandler(
        "general.updateSettings", {{"logLevel", value}});
}

void SettingsWindow::applyClipboardFromControls() {
    if (m_loading) return;
    auto& mb = tools3000::core::MessageBridge::instance();
    nlohmann::json payload = {
        {"enabled", isChecked(m_clipEnabled)},
        {"captureImages", isChecked(m_clipImages)},
        {"captureFiles", isChecked(m_clipFiles)},
        {"autoPaste", isChecked(m_clipAutoPaste)},
        {"singleClickPaste", isChecked(m_clipSingleClick)},
        {"hideOnPaste", isChecked(m_clipHidePaste)},
        {"hideOnBlur", isChecked(m_clipHideBlur)},
        {"maxItems", parseIntEdit(m_clipMaxItems, 100)},
        {"maxDays", parseIntEdit(m_clipMaxDays, 30)}
    };
    if (mb.hasHandler("clipboard.updateSettings")) {
        mb.invokeHandler("clipboard.updateSettings", payload);
    } else {
        auto s = tools3000::clipboard::ClipboardManager::instance().getSettings();
        s.enabled = payload["enabled"].get<bool>();
        s.captureImages = payload["captureImages"].get<bool>();
        s.captureFiles = payload["captureFiles"].get<bool>();
        s.autoPaste = payload["autoPaste"].get<bool>();
        s.singleClickPaste = payload["singleClickPaste"].get<bool>();
        s.hideOnPaste = payload["hideOnPaste"].get<bool>();
        s.hideOnBlur = payload["hideOnBlur"].get<bool>();
        s.maxItems = payload["maxItems"].get<int>();
        s.maxDays = payload["maxDays"].get<int>();
        tools3000::clipboard::ClipboardManager::instance().updateSettings(s);
    }
}

void SettingsWindow::applySearchFromControls() {
    if (m_loading) return;
    const int sel = static_cast<int>(SendMessageW(m_searchCategory, CB_GETCURSEL, 0, 0));
    const char* category = "app";
    if (sel == 1) category = "all";
    else if (sel == 2) category = "bookmark";
    else if (sel == 3) category = "file";
    auto& mb = tools3000::core::MessageBridge::instance();
    nlohmann::json payload = {
        {"defaultCategory", category},
        {"pinyinEnabled", isChecked(m_searchPinyin)},
        {"hideOnBlur", isChecked(m_searchHideBlur)}
    };
    if (mb.hasHandler("search.saveSettings")) {
        mb.invokeHandler("search.saveSettings", payload);
    } else {
        tools3000::core::ConfigManager::instance().mergePatch({
            {"search", {
                {"defaultCategory", category},
                {"pinyinEnabled", isChecked(m_searchPinyin)},
                {"hideOnBlur", isChecked(m_searchHideBlur)}
            }}
        }, "/search");
    }
}

void SettingsWindow::applyCaptureFromControls() {
    if (m_loading) return;
    auto& mb = tools3000::core::MessageBridge::instance();
    nlohmann::json payload = {
        {"copyToClipboard", isChecked(m_shotCopy)},
        {"saveToFile", isChecked(m_shotSave)},
        {"includeCursor", isChecked(m_shotCursor)},
        {"autoDetectWindow", isChecked(m_shotDetect)}
    };
    if (mb.hasHandler("capture.updateSettings")) {
        mb.invokeHandler("capture.updateSettings", payload);
    } else {
        tools3000::core::ConfigManager::instance().mergePatch({
            {"capture", {
                {"copyToClipboard", isChecked(m_shotCopy)},
                {"saveToFile", isChecked(m_shotSave)},
                {"includeCursor", isChecked(m_shotCursor)},
                {"autoDetectWindow", isChecked(m_shotDetect)}
            }}
        }, "/capture");
    }
}

void SettingsWindow::applyHotkey(const char* name, HWND edit) {
    if (m_loading || !name || !edit) return;
    const std::string hotkey = tools3000::core::WinUtils::wstringToUtf8(windowText(edit));
    tools3000::core::MessageBridge::instance().invokeHandler(
        "hotkey.rebind", {{"name", name}, {"hotkey", hotkey}});
}

void SettingsWindow::quitApp() {
    HWND host = FindWindowW(L"Tools3000_MessageWindow", nullptr);
    if (host) PostMessageW(host, WM_CLOSE, 0, 0);
}

void SettingsWindow::navigateTo(const std::string& path) {
    std::string lower = path;
    for (char& ch : lower) {
        if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
    }
    if (lower.find("clipboard") != std::string::npos) showTab(1);
    else if (lower.find("search") != std::string::npos) showTab(2);
    else if (lower.find("capture") != std::string::npos || lower.find("screenshot") != std::string::npos) showTab(3);
    else showTab(0);
}
void SettingsWindow::pushEventToFrontend(const std::string&, const std::string&) {}

void SettingsWindow::minimize() {
    if (m_hwnd) ShowWindow(m_hwnd, SW_MINIMIZE);
}

void SettingsWindow::toggleMaximize() {
    if (!m_hwnd) return;
    ShowWindow(m_hwnd, IsZoomed(m_hwnd) ? SW_RESTORE : SW_MAXIMIZE);
}

void SettingsWindow::close() {
    hide();
}

void SettingsWindow::dragMove() {
    if (!m_hwnd) return;
    ReleaseCapture();
    SendMessageW(m_hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
}

void SettingsWindow::showSystemMenu(int screenX, int screenY) {
    if (!m_hwnd) return;
    HMENU menu = GetSystemMenu(m_hwnd, FALSE);
    if (!menu) return;
    if (screenX < 0 || screenY < 0) {
        POINT pt{};
        GetCursorPos(&pt);
        screenX = pt.x;
        screenY = pt.y;
    }
    const int cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, screenX, screenY, 0, m_hwnd, nullptr);
    if (cmd) PostMessageW(m_hwnd, WM_SYSCOMMAND, cmd, 0);
}

void SettingsWindow::startResize(const std::string&) {}

bool SettingsWindow::isMaximized() const {
    return m_hwnd && IsZoomed(m_hwnd);
}

void SettingsWindow::restoreFocusToWebView() {
    if (m_hwnd && IsWindow(m_hwnd) && !IsIconic(m_hwnd)) {
        SetForegroundWindow(m_hwnd);
        SetFocus(m_hwnd);
    }
}

void SettingsWindow::paintChrome(HDC dc, const RECT& client) {
    const int d = dpi();
    const int side = scale(164, d);
    uiGlass().begin(dc, client);
    RECT sidebar{0, 0, side, client.bottom};
    uiGlass().fill(sidebar, kSidebar);
    RECT content{side, 0, client.right, client.bottom};
    uiGlass().gradientV(content, UiGlassTokens::BgTop, UiGlassTokens::BgBottom);
    uiGlass().hairlineV(side, scale(18, d), client.bottom - scale(18, d), kSidebar);

    auto unionVisible = [&](const std::vector<HWND>& group) -> RECT {
        RECT box{INT_MAX, INT_MAX, INT_MIN, INT_MIN};
        bool any = false;
        for (HWND hwnd : group) {
            if (!hwnd || !IsWindowVisible(hwnd)) continue;
            RECT rc{};
            GetWindowRect(hwnd, &rc);
            MapWindowPoints(HWND_DESKTOP, m_hwnd, reinterpret_cast<POINT*>(&rc), 2);
            if (hwnd == m_langCombo || hwnd == m_logCombo || hwnd == m_searchCategory ||
                hwnd == m_trayLeftCombo) {
                rc.bottom = rc.top + scale(28, d);
            }
            box.left = (std::min)(box.left, rc.left);
            box.top = (std::min)(box.top, rc.top);
            box.right = (std::max)(box.right, rc.right);
            box.bottom = (std::max)(box.bottom, rc.bottom);
            any = true;
        }
        if (!any) return RECT{0, 0, 0, 0};
        InflateRect(&box, scale(10, d), scale(8, d));
        box.left = side + scale(14, d);
        box.right = client.right - scale(14, d);
        return box;
    };

    auto drawCard = [&](const std::vector<HWND>& group) {
        const RECT card = unionVisible(group);
        if (card.right <= card.left) return;
        uiGlass().glass(card, static_cast<float>(scale(12, d)), kCard);
        std::vector<HWND> visible;
        for (HWND hwnd : group) {
            if (hwnd && IsWindowVisible(hwnd)) visible.push_back(hwnd);
        }
        for (size_t i = 1; i < visible.size(); ++i) {
            RECT a{};
            RECT b{};
            GetWindowRect(visible[i - 1], &a);
            GetWindowRect(visible[i], &b);
            MapWindowPoints(HWND_DESKTOP, m_hwnd, reinterpret_cast<POINT*>(&a), 2);
            MapWindowPoints(HWND_DESKTOP, m_hwnd, reinterpret_cast<POINT*>(&b), 2);
            if (visible[i - 1] == m_langCombo || visible[i - 1] == m_logCombo ||
                visible[i - 1] == m_searchCategory || visible[i - 1] == m_trayLeftCombo) {
                a.bottom = a.top + scale(28, d);
            }
            if (visible[i] == m_langCombo || visible[i] == m_logCombo ||
                visible[i] == m_searchCategory || visible[i] == m_trayLeftCombo) {
                b.bottom = b.top + scale(28, d);
            }
            if (b.top <= a.bottom) continue;
            const int y = (a.bottom + b.top) / 2;
            uiGlass().hairlineH(card.left + scale(16, d), card.right - scale(16, d), y, kCard);
        }
    };

    if (m_tab == 0) {
        drawCard({m_langLabel, m_langCombo, m_autoStart, m_hideTray, m_trayLeftLabel, m_trayLeftCombo,
                  m_logLabel, m_logCombo});
        drawCard({m_quit});
    } else if (m_tab == 1) {
        drawCard({m_clipEnabled, m_clipImages, m_clipFiles, m_clipAutoPaste, m_clipSingleClick,
                  m_clipHidePaste, m_clipHideBlur});
        drawCard({m_clipMaxItemsLabel, m_clipMaxItems, m_clipMaxDaysLabel, m_clipMaxDays,
                  m_clipHotkeyLabel, m_clipHotkey});
    } else if (m_tab == 2) {
        drawCard({m_searchCategoryLabel, m_searchCategory, m_searchHotkeyLabel, m_searchHotkey});
        drawCard({m_searchPinyin, m_searchHideBlur});
    } else {
        drawCard({m_shotHotkeyLabel, m_shotHotkey});
        drawCard({m_shotCopy, m_shotSave, m_shotCursor, m_shotDetect});
    }
    uiGlass().end();
}

LRESULT CALLBACK SettingsWindow::windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    SettingsWindow* self = nullptr;
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lParam);
        self = static_cast<SettingsWindow*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        if (self) self->m_hwnd = hwnd;
    } else {
        self = reinterpret_cast<SettingsWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }

    switch (msg) {
        case WM_CREATE:
            return 0;
        case WM_CTLCOLORSTATIC:
        case WM_CTLCOLOREDIT:
        case WM_CTLCOLORLISTBOX:
        case WM_CTLCOLORBTN: {
            HDC dc = reinterpret_cast<HDC>(wParam);
            SetTextColor(dc, kText);
            const bool edit = msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX;
            SetBkColor(dc, edit ? kEditBg : kCard);
            if (self) {
                if (!self->m_bgBrush) self->m_bgBrush = CreateSolidBrush(kCard);
                if (!self->m_editBrush) self->m_editBrush = CreateSolidBrush(kEditBg);
                return reinterpret_cast<LRESULT>(edit ? self->m_editBrush : self->m_bgBrush);
            }
            break;
        }
        case WM_ERASEBKGND: {
            RECT rc{};
            GetClientRect(hwnd, &rc);
            if (self) self->paintChrome(reinterpret_cast<HDC>(wParam), rc);
            else {
                HBRUSH brush = CreateSolidBrush(kBg);
                FillRect(reinterpret_cast<HDC>(wParam), &rc, brush);
                DeleteObject(brush);
            }
            return 1;
        }
        case WM_PAINT: {
            PAINTSTRUCT ps{};
            HDC dc = BeginPaint(hwnd, &ps);
            RECT rc{};
            GetClientRect(hwnd, &rc);
            if (self) self->paintChrome(dc, rc);
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_SIZE:
            if (self) self->layoutControls();
            return 0;
        case WM_MEASUREITEM: {
            auto* measure = reinterpret_cast<MEASUREITEMSTRUCT*>(lParam);
            if (measure && measure->CtlType == ODT_COMBOBOX) {
                measure->itemHeight = 26;
                return TRUE;
            }
            break;
        }
        case WM_DRAWITEM: {
            const auto* item = reinterpret_cast<DRAWITEMSTRUCT*>(lParam);
            if (!self || !item) break;
            if (item->CtlType == ODT_COMBOBOX) {
                const bool selected = (item->itemState & ODS_SELECTED) != 0;
                HBRUSH brush = CreateSolidBrush(selected ? UiGlassTokens::Selected : kEditBg);
                FillRect(item->hDC, &item->rcItem, brush);
                DeleteObject(brush);
                wchar_t text[128]{};
                UINT itemId = item->itemID;
                if (itemId == static_cast<UINT>(-1)) {
                    const LRESULT cur = SendMessageW(item->hwndItem, CB_GETCURSEL, 0, 0);
                    if (cur >= 0) itemId = static_cast<UINT>(cur);
                }
                if (itemId != static_cast<UINT>(-1)) {
                    SendMessageW(item->hwndItem, CB_GETLBTEXT, itemId, reinterpret_cast<LPARAM>(text));
                }
                RECT textRc = item->rcItem;
                textRc.left += 10;
                drawSettingsText(item->hDC, textRc, text, self->m_font, kText, false);
                return TRUE;
            }
            if (item->CtlType != ODT_BUTTON) break;
            const bool nav = item->CtlID == IDC_NAV_GENERAL || item->CtlID == IDC_NAV_CLIPBOARD ||
                             item->CtlID == IDC_NAV_SEARCH || item->CtlID == IDC_NAV_CAPTURE;
            const bool selected =
                (item->CtlID == IDC_NAV_GENERAL && self->m_tab == 0) ||
                (item->CtlID == IDC_NAV_CLIPBOARD && self->m_tab == 1) ||
                (item->CtlID == IDC_NAV_SEARCH && self->m_tab == 2) ||
                (item->CtlID == IDC_NAV_CAPTURE && self->m_tab == 3);
            COLORREF fill = nav ? (selected ? UiGlassTokens::ChipOn : kSidebar) : UiGlassTokens::Tile;
            if (!nav && (item->itemState & ODS_SELECTED)) fill = RGB(64, 28, 28);
            HBRUSH brush = CreateSolidBrush(nav ? kSidebar : kBg);
            FillRect(item->hDC, &item->rcItem, brush);
            DeleteObject(brush);
            uiGlass().begin(item->hDC, item->rcItem);
            if (nav) {
                if (selected) uiGlass().lightPill(item->rcItem, 8.0f);
            } else {
                uiGlass().glass(item->rcItem, 8.0f, fill, false);
            }
            uiGlass().end();
            wchar_t text[128]{};
            GetWindowTextW(item->hwndItem, text, 128);
            drawSettingsText(item->hDC, item->rcItem, text, self->m_font,
                             nav ? (selected ? UiGlassTokens::ChipOnText : kText) : UiGlassTokens::Danger, true);
            return TRUE;
        }
        case WM_COMMAND: {
            if (!self) break;
            const int id = LOWORD(wParam);
            const int code = HIWORD(wParam);
            if (id == IDC_NAV_GENERAL && code == BN_CLICKED) self->showTab(0);
            else if (id == IDC_NAV_CLIPBOARD && code == BN_CLICKED) self->showTab(1);
            else if (id == IDC_NAV_SEARCH && code == BN_CLICKED) self->showTab(2);
            else if (id == IDC_NAV_CAPTURE && code == BN_CLICKED) self->showTab(3);
            else if (id == IDC_LANG && code == CBN_SELCHANGE) self->applyLanguage();
            else if (id == IDC_AUTOSTART && code == BN_CLICKED) {
                self->applyAutoStart(isChecked(self->m_autoStart));
            } else if (id == IDC_HIDETRAY && code == BN_CLICKED) {
                self->applyHideTray(isChecked(self->m_hideTray));
            } else if (id == IDC_TRAYLEFT && code == CBN_SELCHANGE) self->applyTrayLeftClick();
            else if (id == IDC_LOGLEVEL && code == CBN_SELCHANGE) self->applyLogLevel();
            else if (id == IDC_QUIT && code == BN_CLICKED) self->quitApp();
            else if ((id == IDC_CLIP_ENABLED || id == IDC_CLIP_IMAGES || id == IDC_CLIP_FILES ||
                      id == IDC_CLIP_AUTOPASTE || id == IDC_CLIP_SINGLE || id == IDC_CLIP_HIDEPASTE ||
                      id == IDC_CLIP_HIDEBLUR) && code == BN_CLICKED) {
                self->applyClipboardFromControls();
            } else if ((id == IDC_CLIP_MAXITEMS || id == IDC_CLIP_MAXDAYS) && code == EN_KILLFOCUS) {
                self->applyClipboardFromControls();
            } else if (id == IDC_CLIP_HOTKEY && code == EN_KILLFOCUS) {
                self->applyHotkey("Toggle Clipboard", self->m_clipHotkey);
            } else if (id == IDC_SEARCH_CATEGORY && code == CBN_SELCHANGE) {
                self->applySearchFromControls();
            } else if ((id == IDC_SEARCH_PINYIN || id == IDC_SEARCH_HIDEBLUR) && code == BN_CLICKED) {
                self->applySearchFromControls();
            } else if (id == IDC_SEARCH_HOTKEY && code == EN_KILLFOCUS) {
                self->applyHotkey("Toggle Search", self->m_searchHotkey);
            } else if ((id == IDC_SHOT_COPY || id == IDC_SHOT_SAVE || id == IDC_SHOT_CURSOR ||
                        id == IDC_SHOT_DETECT) && code == BN_CLICKED) {
                self->applyCaptureFromControls();
            } else if (id == IDC_SHOT_HOTKEY && code == EN_KILLFOCUS) {
                self->applyHotkey("Screenshot", self->m_shotHotkey);
            }
            return 0;
        }
        case WM_CLOSE: {
            const bool wasVisible = self && self->isVisible();
            if (self) self->hide();
            const bool hideTray = tools3000::tray::TrayIcon::isHiddenByConfig();
            if (!hideTray) tools3000::tray::TrayIcon::instance().ensureCreated();
            if (wasVisible && !hideTray) {
                const bool zh = tools3000::core::isUiLanguageChinese();
                tools3000::tray::TrayIcon::instance().showNotification(
                    L"Tools3000",
                    zh ? L"已收到系统托盘，程序仍在运行。右键托盘图标可以退出。"
                       : L"Minimized to the notification area. Right-click the tray icon to exit.");
            }
            return 0;
        }
        case WM_DPICHANGED: {
            const RECT* suggested = reinterpret_cast<RECT*>(lParam);
            if (suggested) {
                SetWindowPos(hwnd, nullptr, suggested->left, suggested->top,
                             suggested->right - suggested->left, suggested->bottom - suggested->top,
                             SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if (self) self->layoutControls();
            return 0;
        }
        case WM_KEYDOWN:
            if (wParam == VK_ESCAPE) {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
                return 0;
            }
            if (self && wParam == VK_RETURN) {
                HWND focus = GetFocus();
                if (focus == self->m_clipHotkey) self->applyHotkey("Toggle Clipboard", self->m_clipHotkey);
                else if (focus == self->m_searchHotkey) self->applyHotkey("Toggle Search", self->m_searchHotkey);
                else if (focus == self->m_shotHotkey) self->applyHotkey("Screenshot", self->m_shotHotkey);
                else if (focus == self->m_clipMaxItems || focus == self->m_clipMaxDays) self->applyClipboardFromControls();
                return 0;
            }
            break;
        case WM_DESTROY:
            if (self) {
                self->m_hwnd = nullptr;
                self->m_visible = false;
            }
            return 0;
        default:
            break;
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

}  // namespace tools3000::ui
