#include "ui/NativeCommandWindow.h"
#include "ui/UiGlass.h"
#include "ui/UiTextDraw.h"

#include "clipboard/ClipboardManager.h"
#include "core/config/ConfigManager.h"
#include "core/stats/FeatureUsage.h"
#include "core/utils/WinUtils.h"
#include "search/BrowserBookmarkIndex.h"
#include "search/GhostDownloadBridge.h"
#include "search/InstalledAppIndex.h"
#include "search/LinkOpenRules.h"
#include "search/SearchQueryConfigUtils.h"
#include "search/SearchTextMatcher.h"
#include "search/SystemCommandCatalog.h"

#include <commctrl.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <dwmapi.h>
#include <imm.h>
#include <uxtheme.h>
#include <windowsx.h>

#pragma comment(lib, "imm32.lib")

#pragma comment(lib, "uxtheme.lib")

#include <algorithm>
#include <atomic>
#include <cctype>
#include <mutex>
#include <string>
#include <thread>
#include <unordered_map>
#include <vector>

namespace tools3000::ui {
namespace {

constexpr COLORREF kBackground = UiGlassTokens::Bg;
constexpr COLORREF kSelected = UiGlassTokens::Selected;
constexpr COLORREF kText = UiGlassTokens::Text;
constexpr COLORREF kMuted = UiGlassTokens::Muted;
constexpr COLORREF kSelectionFill = RGB(69, 97, 133);
constexpr int kMaxVisibleRows = 8;

std::wstring utf8ToWide(const std::string& text) {
    return tools3000::core::WinUtils::utf8ToWstring(text);
}

std::string wideToUtf8(const std::wstring& text) {
    return tools3000::core::WinUtils::wstringToUtf8(text);
}

std::wstring lowerWide(std::wstring text) {
    if (!text.empty()) {
        CharLowerBuffW(text.data(), static_cast<DWORD>(text.size()));
    }
    return text;
}

bool preferChinese() {
    const std::string lang = tools3000::core::ConfigManager::instance().get<std::string>(
        "/general/language", "zh-CN");
    return lang.empty() || (lang.size() >= 2 && (lang[0] == 'z' || lang[0] == 'Z'));
}

bool launcherHideOnBlur() {
    return tools3000::core::ConfigManager::instance().get<bool>("/search/hideOnBlur", true);
}

std::string launcherDefaultCategory() {
    return tools3000::core::ConfigManager::instance().get<std::string>("/search/defaultCategory", "app");
}

bool launcherPinyinEnabled() {
    return tools3000::search::resolveEffectivePinyinEnabled(
        tools3000::core::ConfigManager::instance());
}

bool takeColonPrefix(const std::string& query, std::string_view keyword, std::string& rest) {
    const size_t offset = tools3000::search::text_match::matchColonPrefixLength(query, keyword);
    if (offset == 0) return false;
    rest = query.substr(offset);
    while (!rest.empty() && (rest.front() == ' ' || rest.front() == '\t')) rest.erase(rest.begin());
    return true;
}

bool diskServiceQuery(const std::string& query, std::string& serviceQuery, std::string& rest,
                      bool& filesOnly, bool& bothNames) {
    bothNames = false;
    // c: 是「搜内容」的短前缀，但 c:\ / c：\ 是盘符。必须先认路径，否则 c:\Users 会被当成内容搜索。
    if (tools3000::search::text_match::isDriveLetterPathPrefix(query)) {
        rest = query;
        filesOnly = false;
        serviceQuery = query;
        return true;
    }
    if (query.size() >= 2 && query[0] == '\\' && query[1] == '\\') {
        rest = query;
        filesOnly = false;
        serviceQuery = query;
        return true;
    }
    struct Item { const char* key; const char* canonical; bool files; };
    static constexpr Item kKeys[] = {
        {"content", "content", false}, {"file", "file", true}, {"folder", "folder", false},
        {"regex", "regex", false}, {"path", "path", false}, {"parent", "parent", false},
        {"ext", "ext", false}, {"size", "size", false}, {"date", "date", false},
        {"code", "code", false}, {"doc", "doc", false}, {"pic", "pic", false},
        {"dir", "dir", false}, {"dm", "dm", false}, {"c", "c", false}
    };
    for (const auto& item : kKeys) {
        if (!takeColonPrefix(query, item.key, rest)) continue;
        filesOnly = item.files;
        serviceQuery = std::string(item.canonical) + ":" + rest;
        return true;
    }
    if (takeColonPrefix(query, "文件", rest)) {
        filesOnly = true;
        serviceQuery = "file:" + rest;
        return true;
    }
    if (takeColonPrefix(query, "内容", rest) || takeColonPrefix(query, "文档内容", rest)) {
        filesOnly = false;
        serviceQuery = "content:" + rest;
        return true;
    }
    if (takeColonPrefix(query, "文件夹", rest)) {
        filesOnly = false;
        serviceQuery = "folder:" + rest;
        return true;
    }
    if (takeColonPrefix(query, "f", rest) &&
        (rest.empty() || (rest[0] != '\\' && rest[0] != '/'))) {
        filesOnly = false;
        bothNames = true;
        serviceQuery = rest;
        return true;
    }
    return false;
}

bool startsWith(const std::string& text, const char* prefix) {
    const size_t n = std::char_traits<char>::length(prefix);
    return text.size() >= n && text.compare(0, n, prefix) == 0;
}

bool isFilesystemPath(const std::wstring& text) {
    if (text.size() >= 3 && text[1] == L':' && (text[2] == L'\\' || text[2] == L'/')) return true;
    return text.size() >= 2 && text[0] == L'\\' && text[1] == L'\\';
}

std::wstring leafName(std::wstring path) {
    while (!path.empty() && (path.back() == L'\\' || path.back() == L'/')) path.pop_back();
    const auto pos = path.find_last_of(L"\\/");
    if (pos != std::wstring::npos) path.erase(0, pos + 1);
    const auto dot = path.find_last_of(L'.');
    if (dot != std::wstring::npos && dot > 0) path.erase(dot);
    return path;
}

std::wstring parentLeaf(const std::wstring& path) {
    std::wstring trimmed = path;
    while (!trimmed.empty() && (trimmed.back() == L'\\' || trimmed.back() == L'/')) trimmed.pop_back();
    const auto slash = trimmed.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return {};
    trimmed.erase(slash);
    while (!trimmed.empty() && (trimmed.back() == L'\\' || trimmed.back() == L'/')) trimmed.pop_back();
    const auto parent = trimmed.find_last_of(L"\\/");
    if (parent == std::wstring::npos) return trimmed.size() <= 3 ? std::wstring{} : trimmed;
    return trimmed.substr(parent + 1);
}

std::wstring displayTitle(std::wstring name) {
    if (name.find(L'\\') != std::wstring::npos || name.find(L'/') != std::wstring::npos || isFilesystemPath(name)) {
        name = leafName(name);
    }
    return name;
}

std::wstring everythingExe() {
    static std::wstring cached;
    static bool resolved = false;
    if (resolved) return cached;
    resolved = true;
    auto readable = [](const wchar_t* path) -> bool {
        if (!path || !path[0]) return false;
        const DWORD attr = GetFileAttributesW(path);
        return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0;
    };
    const wchar_t* keys[] = {
        L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Everything.exe",
        L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Everything.exe",
    };
    for (HKEY root : {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}) {
        for (const wchar_t* keyPath : keys) {
            HKEY key = nullptr;
            if (RegOpenKeyExW(root, keyPath, 0, KEY_QUERY_VALUE, &key) != ERROR_SUCCESS) continue;
            wchar_t buffer[MAX_PATH]{};
            DWORD bytes = sizeof(buffer);
            DWORD type = 0;
            const LSTATUS status = RegQueryValueExW(
                key, nullptr, nullptr, &type, reinterpret_cast<BYTE*>(buffer), &bytes);
            RegCloseKey(key);
            if (status == ERROR_SUCCESS && (type == REG_SZ || type == REG_EXPAND_SZ) && readable(buffer)) {
                cached = buffer;
                return cached;
            }
        }
    }
    const wchar_t* candidates[] = {
        L"C:\\Program Files\\Everything\\Everything.exe",
        L"C:\\Program Files (x86)\\Everything\\Everything.exe",
    };
    for (const wchar_t* candidate : candidates) {
        if (readable(candidate)) {
            cached = candidate;
            return cached;
        }
    }
    return cached;
}

std::wstring everythingSearchText(const std::string& query, const std::string& serviceQuery,
                                  const std::string& rest, bool bothNames) {
    if (bothNames) return utf8ToWide(rest);
    const bool drive = query.size() >= 3 &&
        std::isalpha(static_cast<unsigned char>(query[0])) && query[1] == ':' &&
        (query[2] == '\\' || query[2] == '/');
    if (drive) return utf8ToWide(query);
    if (query.size() >= 2 && query[0] == '\\' && query[1] == '\\') return utf8ToWide(query);
    if (rest.empty()) return {};
    // 启动器里的 c: 是内容搜索，Everything 认的是 content:
    if (serviceQuery.rfind("c:", 0) == 0) return utf8ToWide("content:" + rest);
    return utf8ToWide(serviceQuery);
}

bool openEverything(const std::wstring& search) {
    const std::wstring exe = everythingExe();
    if (exe.empty()) return false;
    std::wstring sanitized;
    sanitized.reserve(search.size());
    for (wchar_t ch : search) {
        if (ch == L'"' || ch == L'\r' || ch == L'\n') sanitized.push_back(L' ');
        else sanitized.push_back(ch);
    }
    std::wstring params;
    if (!sanitized.empty()) params = L"-search \"" + sanitized + L"\"";
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = exe.c_str();
    info.lpParameters = params.empty() ? nullptr : params.c_str();
    info.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&info) == TRUE;
}

void openPath(const std::string& path) {
    if (startsWith(path, "cmd://")) {
        const std::string id = tools3000::search::SystemCommandCatalog::extractCommandIdFromUri(path);
        tools3000::search::SystemCommandCatalog::executeWhitelistedCommand(id, false);
        return;
    }
    const std::wstring wide = utf8ToWide(path);
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = wide.c_str();
    info.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&info);
}

void runCommandLine(const std::wstring& command) {
    if (command.empty()) return;
    int argc = 0;
    wchar_t** argv = CommandLineToArgvW(command.c_str(), &argc);
    if (!argv || argc <= 0) {
        openPath(wideToUtf8(command));
        if (argv) LocalFree(argv);
        return;
    }
    std::wstring params;
    for (int i = 1; i < argc; ++i) {
        if (!params.empty()) params.push_back(L' ');
        if (wcschr(argv[i], L' ') != nullptr) {
            params.push_back(L'"');
            params += argv[i];
            params.push_back(L'"');
        } else {
            params += argv[i];
        }
    }
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = argv[0];
    info.lpParameters = params.empty() ? nullptr : params.c_str();
    info.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&info);
    LocalFree(argv);
}

std::mutex& uninstallMutex() {
    static std::mutex mutex;
    return mutex;
}

std::unordered_map<std::wstring, std::wstring>& uninstallCommandMap() {
    static std::unordered_map<std::wstring, std::wstring> commands;
    return commands;
}

std::atomic<bool>& uninstallReady() {
    static std::atomic<bool> ready{false};
    return ready;
}

std::atomic<bool>& uninstallLoading() {
    static std::atomic<bool> loading{false};
    return loading;
}

void loadUninstallCommandsLocked() {
    auto& commands = uninstallCommandMap();
    if (uninstallReady().load(std::memory_order_acquire)) return;
    auto scan = [&](HKEY root, const wchar_t* subkey) {
        HKEY key = nullptr;
        if (RegOpenKeyExW(root, subkey, 0, KEY_READ, &key) != ERROR_SUCCESS) return;
        DWORD index = 0;
        wchar_t name[256];
        for (;;) {
            DWORD nameLen = static_cast<DWORD>(std::size(name));
            const LSTATUS status = RegEnumKeyExW(
                key, index++, name, &nameLen, nullptr, nullptr, nullptr, nullptr);
            if (status != ERROR_SUCCESS) break;
            HKEY item = nullptr;
            if (RegOpenKeyExW(key, name, 0, KEY_READ, &item) != ERROR_SUCCESS) continue;
            DWORD systemComponent = 0;
            DWORD bytes = sizeof(systemComponent);
            RegGetValueW(item, nullptr, L"SystemComponent", RRF_RT_REG_DWORD, nullptr, &systemComponent, &bytes);
            wchar_t display[512]{};
            bytes = sizeof(display);
            const bool hasName = RegGetValueW(
                item, nullptr, L"DisplayName", RRF_RT_REG_SZ, nullptr, display, &bytes) == ERROR_SUCCESS &&
                display[0] != L'\0';
            wchar_t command[1024]{};
            bytes = sizeof(command);
            const bool hasCommand = hasName && RegGetValueW(
                item, nullptr, L"UninstallString", RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                nullptr, command, &bytes) == ERROR_SUCCESS && command[0] != L'\0';
            if (hasCommand && systemComponent != 1) {
                wchar_t expanded[1024]{};
                ExpandEnvironmentStringsW(command, expanded, static_cast<DWORD>(std::size(expanded)));
                std::wstring keyName = lowerWide(display);
                if (!keyName.empty() && commands.find(keyName) == commands.end()) {
                    commands.emplace(std::move(keyName), expanded);
                }
            }
            RegCloseKey(item);
        }
        RegCloseKey(key);
    };
    scan(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    scan(HKEY_LOCAL_MACHINE, L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    scan(HKEY_CURRENT_USER, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    uninstallReady().store(true, std::memory_order_release);
}

void prefetchUninstallCommands() {
    if (uninstallReady().load(std::memory_order_acquire)) return;
    bool expected = false;
    if (!uninstallLoading().compare_exchange_strong(expected, true, std::memory_order_acq_rel)) return;
    std::thread([]() {
        std::lock_guard lock(uninstallMutex());
        loadUninstallCommandsLocked();
        uninstallLoading().store(false, std::memory_order_release);
    }).detach();
}

bool uninstallDisplayMatches(const std::wstring& display, const std::wstring& app) {
    if (display == app) return true;
    if (app.size() < 2 || display.size() <= app.size()) return false;
    if (display.compare(0, app.size(), app) != 0) return false;
    const wchar_t sep = display[app.size()];
    if (sep != L' ' && sep != L'(') return false;
    bool versionHint = display.find(L"版本", app.size()) != std::wstring::npos;
    for (size_t i = app.size(); i < display.size() && !versionHint; ++i) {
        if (display[i] >= L'0' && display[i] <= L'9') versionHint = true;
    }
    return versionHint;
}

std::wstring findUninstallCommand(const std::wstring& appName) {
    if (!uninstallReady().load(std::memory_order_acquire)) {
        prefetchUninstallCommands();
        return {};
    }
    const std::wstring key = lowerWide(appName);
    if (key.size() < 2) return {};
    std::lock_guard lock(uninstallMutex());
    const auto& commands = uninstallCommandMap();
    const auto exact = commands.find(key);
    if (exact != commands.end()) return exact->second;

    // 注册表 DisplayName 经常带版本号，例如「Notepad-- 版本 3.8.0」。
    // 只接受应用名后面跟空格或括号、并且后面像版本号的项；多条同时命中则放弃，避免误卸。
    const std::wstring* matched = nullptr;
    for (const auto& [display, command] : commands) {
        if (!uninstallDisplayMatches(display, key)) continue;
        if (matched) return {};
        matched = &command;
    }
    return matched ? *matched : std::wstring{};
}

HICON fallbackAppIcon() {
    static HICON cached = [] {
        SHSTOCKICONINFO info{};
        info.cbSize = sizeof(info);
        HICON icon = nullptr;
        // SIID_APPLICATION = 2：系统通用应用程序图标
        if (SUCCEEDED(SHGetStockIconInfo(static_cast<SHSTOCKICONID>(2), SHGSI_ICON, &info))) {
            icon = info.hIcon;
        }
        return icon;
    }();
    return cached;
}

HICON iconFromImageFactory(const std::wstring& path) {
    static const bool comReady = [] {
        // UI 线程通常已初始化 COM（WebView2），此处兜底；已被占用则视为可用
        return SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)) || true;
    }();
    (void)comReady;
    IShellItem* item = nullptr;
    if (FAILED(SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&item))) || !item) {
        return nullptr;
    }
    HICON icon = nullptr;
    IShellItemImageFactory* factory = nullptr;
    if (SUCCEEDED(item->QueryInterface(IID_PPV_ARGS(&factory))) && factory) {
        HBITMAP bitmap = nullptr;
        constexpr int kSize = 32;
        // 0x04 = SIIGBF_ICONONLY, 0x01 = SIIGBF_BIGGERSIZE（部分 SDK 版本未暴露枚举名）
        const int kFlags = 0x04 | 0x01;
        SIZE imageSize{};
        imageSize.cx = kSize;
        imageSize.cy = kSize;
        if (SUCCEEDED(factory->GetImage(imageSize, static_cast<SIIGBF>(kFlags), &bitmap)) && bitmap) {
            ICONINFO ii{};
            ii.fIcon = TRUE;
            ii.hbmColor = bitmap;
            ii.hbmMask = CreateBitmap(kSize, kSize, 1, 1, nullptr);
            icon = CreateIconIndirect(&ii);
            if (ii.hbmMask) DeleteObject(ii.hbmMask);
            DeleteObject(bitmap);
        }
        factory->Release();
    }
    item->Release();
    return icon;
}

HICON iconForPath(const std::wstring& path) {
    if (path.empty()) return fallbackAppIcon();
    static std::unordered_map<std::wstring, HICON> cache;
    const auto found = cache.find(path);
    if (found != cache.end()) return found->second;
    HICON icon = nullptr;
    if (path.rfind(L"shell:", 0) != 0) {
        SHFILEINFOW info{};
        if (SHGetFileInfoW(path.c_str(), 0, &info, sizeof(info), SHGFI_ICON | SHGFI_SMALLICON)) {
            icon = info.hIcon;
        }
    }
    if (!icon) icon = iconFromImageFactory(path);
    if (!icon) icon = fallbackAppIcon();
    cache.emplace(path, icon);
    return icon;
}

int scale(int value, int dpi) {
    return MulDiv(value, dpi, 96);
}

constexpr UINT_PTR kFocusWatchTimer = 7;
constexpr UINT_PTR kFileRetryTimer = 8;
constexpr UINT_PTR kCaretBlinkTimer = 3;
constexpr UINT_PTR kShowAnimTimer = 4;
constexpr uint64_t kShowAnimMs = 110;
constexpr int kShowAnimOffset = 8;
constexpr size_t kMaxInputChars = 512;

bool isInputMethodWindow(HWND hwnd) {
    if (!hwnd) return false;
    wchar_t cls[64]{};
    GetClassNameW(hwnd, cls, 64);
    return wcscmp(cls, L"IME") == 0 ||
        wcscmp(cls, L"MSCTFIME UI") == 0 ||
        wcscmp(cls, L"CiceroUIWndFrame") == 0;
}

bool isTextInputHost(HWND hwnd) {
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid == 0 || pid == GetCurrentProcessId()) return false;
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return false;
    wchar_t path[MAX_PATH]{};
    DWORD size = MAX_PATH;
    const BOOL ok = QueryFullProcessImageNameW(process, 0, path, &size);
    CloseHandle(process);
    if (!ok) return false;
    const wchar_t* base = path;
    for (const wchar_t* cursor = path; *cursor; ++cursor) {
        if (*cursor == L'\\' || *cursor == L'/') base = cursor + 1;
    }
    return _wcsicmp(base, L"TextInputHost.exe") == 0;
}

bool belongsToLauncher(HWND hwnd, HWND launcher) {
    if (!hwnd || !launcher) return false;
    return hwnd == launcher || IsChild(launcher, hwnd) || GetAncestor(hwnd, GA_ROOT) == launcher;
}

void forceForeground(HWND hwnd) {
    if (!hwnd) return;
    const HWND foreground = GetForegroundWindow();
    const DWORD foregroundThread = foreground ? GetWindowThreadProcessId(foreground, nullptr) : 0;
    const DWORD currentThread = GetCurrentThreadId();
    const bool attached = foregroundThread && foregroundThread != currentThread &&
        AttachThreadInput(currentThread, foregroundThread, TRUE);
    AllowSetForegroundWindow(ASFW_ANY);
    SetForegroundWindow(hwnd);
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
    if (attached) AttachThreadInput(currentThread, foregroundThread, FALSE);
}

// GDI 分段混排绘制：全家桶统一用 HarmonyOS Sans SC（拉丁+CJK 同源，观感最统一），
// 分段逻辑保留（以后想给拉丁换脸只改一处）。
// 纯 GDI 路径，列表行与输入框共用同一实现，杜绝不同绘制路径导致的字体不一致。
class MixedText {
public:
    bool draw(HDC dc, const RECT& bounds, const wchar_t* text, int length, int px,
              COLORREF color, bool alignRight, int selectStart, int selectEnd, bool caret,
              bool trim, int originDx = 0, int caretPos = -1) {
        if (!dc || !text) return false;
        if (length < 0) length = static_cast<int>(wcslen(text));
        HFONT latin = nullptr;
        HFONT cjk = nullptr;
        if (!ensure(px, latin, cjk)) return false;
        m_measurePx = px;
        const int width = bounds.right - bounds.left;
        const int height = bounds.bottom - bounds.top;
        if (width < 1 || height < 1) return false;

        std::wstring work(text, static_cast<size_t>(length));
        std::vector<int> edges;   // edges[i] = 第 i 个字符左缘 x（长度为 n+1）
        std::vector<HFONT> fonts; // 每个字符对应的字体
        int textHeight = 0;
        measure(dc, work, latin, cjk, edges, fonts, textHeight);
        if (trim && !work.empty() && edges.back() > width) {
            // 末尾省略号裁剪
            static const wchar_t kEllipsis[] = L"\x2026";
            const int ellipsisWidth = uiText().width(kEllipsis, px);
            while (!work.empty()) {
                measure(dc, work, latin, cjk, edges, fonts, textHeight);
                if (edges.back() + ellipsisWidth <= width) break;
                work.pop_back();
            }
            work += kEllipsis;
            measure(dc, work, latin, cjk, edges, fonts, textHeight);
        }

        int originX = bounds.left + originDx;
        if (alignRight && edges.back() < width) originX += width - edges.back();
        const int textTop = bounds.top + (height - textHeight) / 2;
        const int textBottom = textTop + textHeight;

        // SaveDC/RestoreDC 配对裁剪：SelectObject(HRGN)+NULL 恢复是无效操作，
        // 会把裁剪区残留在 DC 上导致后续行图标被整体裁掉
        const int savedDc = SaveDC(dc);
        IntersectClipRect(dc, bounds.left, bounds.top, bounds.right, bounds.bottom);

        SetBkMode(dc, TRANSPARENT);
        if (selectEnd > selectStart && selectStart >= 0 &&
            selectEnd <= static_cast<int>(work.size())) {
            RECT mark{
                originX + edges[static_cast<size_t>(selectStart)],
                textTop,
                originX + edges[static_cast<size_t>(selectEnd)],
                textBottom
            };
            HBRUSH selection = CreateSolidBrush(kSelectionFill);
            FillRect(dc, &mark, selection);
            DeleteObject(selection);
        }

        RECT textRc{originX, bounds.top, bounds.right, bounds.bottom};
        uiText().draw(dc, textRc, work.c_str(), px, color, false, false);

        if (caret) {
            const int rawIndex = caretPos >= 0 ? caretPos : selectEnd;
            const int index = (std::max)(0, (std::min)(rawIndex, static_cast<int>(work.size())));
            const int caretX = originX + edges[static_cast<size_t>(index)];
            HPEN pen = CreatePen(PS_SOLID, 1, color);
            HGDIOBJ old = SelectObject(dc, pen);
            MoveToEx(dc, caretX, textTop + 2, nullptr);
            LineTo(dc, caretX, textBottom - 2);
            SelectObject(dc, old);
            DeleteObject(pen);
        }

        RestoreDC(dc, savedDc);
        return true;
    }

    // 仅测量不绘制：返回每个字符左缘 x（长度 n+1）与文本高度
    bool layout(HDC dc, const std::wstring& text, int px,
                std::vector<int>& edgesOut, int& heightOut) {
        HFONT latin = nullptr;
        HFONT cjk = nullptr;
        if (!dc || !ensure(px, latin, cjk)) return false;
        m_measurePx = px;
        std::vector<HFONT> fonts;
        measure(dc, text, latin, cjk, edgesOut, fonts, heightOut);
        return true;
    }

private:
    static bool isLatinGlyph(wchar_t ch) {
        return (ch >= 0x0020 && ch <= 0x007E) || (ch >= 0x00A0 && ch <= 0x024F);
    }

    static HFONT createFont(const wchar_t* face, int px) {
        // 灰阶抗锯齿：ClearType 在深色底上会产生红蓝彩边，看起来像重影/叠印
        return CreateFontW(-px, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                           OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                           DEFAULT_PITCH, face);
    }

    bool ensure(int px, HFONT& latin, HFONT& cjk) {
        for (const auto& entry : m_sizes) {
            if (entry.px == px) {
                latin = entry.latin;
                cjk = entry.cjk;
                return true;
            }
        }
        if (m_sizes.size() >= 8) {
            for (auto& entry : m_sizes) {
                if (entry.latin) DeleteObject(entry.latin);
                if (entry.cjk) DeleteObject(entry.cjk);
            }
            m_sizes.clear();
        }
        SizeFonts entry{px, createFont(L"HarmonyOS Sans SC", px), createFont(L"HarmonyOS Sans SC", px)};
        if (!entry.latin || !entry.cjk) {
            if (entry.latin) DeleteObject(entry.latin);
            if (entry.cjk) DeleteObject(entry.cjk);
            return false;
        }
        m_sizes.push_back(entry);
        latin = entry.latin;
        cjk = entry.cjk;
        return true;
    }

    void measure(HDC, const std::wstring& work, HFONT latin, HFONT,
                 std::vector<int>& edges, std::vector<HFONT>& fonts, int& textHeight) {
        const int length = static_cast<int>(work.size());
        fonts.assign(static_cast<size_t>(length), latin);
        if (!uiText().caretEdges(work.c_str(), length, m_measurePx, edges, textHeight)) {
            edges.assign(static_cast<size_t>(length) + 1, 0);
            textHeight = (std::max)(m_measurePx, 1);
        }
    }

    struct SizeFonts {
        int px = 0;
        HFONT latin = nullptr;
        HFONT cjk = nullptr;
    };
    std::vector<SizeFonts> m_sizes;
    int m_measurePx = 16;
};

MixedText& mixedText() {
    static MixedText text;
    return text;
}

}  // namespace

NativeCommandWindow& NativeCommandWindow::instance() {
    static NativeCommandWindow window;
    return window;
}

bool NativeCommandWindow::isVisible() const {
    return m_hwnd && IsWindowVisible(m_hwnd);
}

int NativeCommandWindow::dpi() const {
    if (m_hwnd) {
        const UINT value = GetDpiForWindow(m_hwnd);
        if (value != 0) return static_cast<int>(value);
    }
    return 96;
}

int NativeCommandWindow::queryHeight() const {
    return scale(56, dpi());
}

int NativeCommandWindow::rowHeight() const {
    return scale(52, dpi());
}

int NativeCommandWindow::rowAtPoint(int y) const {
    const int top = queryHeight();
    if (y < top) return -1;
    const int index = (y - top) / rowHeight();
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return -1;
    return index;
}

void NativeCommandWindow::armHoverGate() {
    GetCursorPos(&m_hoverGateOrigin);
    m_hoverArmed = false;
}

bool NativeCommandWindow::hoverMovedEnough() {
    if (m_hoverArmed) return true;
    POINT now{};
    GetCursorPos(&now);
    const int dx = now.x - m_hoverGateOrigin.x;
    const int dy = now.y - m_hoverGateOrigin.y;
    const int threshX = (std::max)(4, GetSystemMetrics(SM_CXDRAG));
    const int threshY = (std::max)(4, GetSystemMetrics(SM_CYDRAG));
    const int adx = dx < 0 ? -dx : dx;
    const int ady = dy < 0 ? -dy : dy;
    if (adx < threshX && ady < threshY) return false;
    m_hoverArmed = true;
    return true;
}

void NativeCommandWindow::toggleSearch() {
    if (isVisible() && !m_clipboard && GetForegroundWindow() == m_hwnd) {
        hide();
        return;
    }
    tools3000::core::FeatureUsage::note("search.box");
    show(false);
}

void NativeCommandWindow::toggleClipboard() {
    if (isVisible() && m_clipboard && GetForegroundWindow() == m_hwnd) {
        hide();
        return;
    }
    show(true);
}

void NativeCommandWindow::hide() {
    if (!m_hwnd) return;
    KillTimer(m_hwnd, kFocusWatchTimer);
    KillTimer(m_hwnd, kFileRetryTimer);
    m_fileRetryLeft = 0;
    KillTimer(m_hwnd, kShowAnimTimer);
    m_animating = false;
    SetLayeredWindowAttributes(m_hwnd, 0, 255, LWA_ALPHA);
    if (m_view) {
        KillTimer(m_view, kCaretBlinkTimer);
        if (m_dragSelecting) {
            m_dragSelecting = false;
            ReleaseCapture();
        }
    }
    m_composition.clear();
    SetWindowPos(m_hwnd, HWND_NOTOPMOST, 0, 0, 0, 0,
                 SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

void NativeCommandWindow::ensureFonts() {
    const int current = dpi();
    if (m_font && m_fontDpi == current) return;
    if (m_font) DeleteObject(m_font);
    if (m_badgeFont) DeleteObject(m_badgeFont);
    m_font = CreateFontW(
        -scale(18, current), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
        L"HarmonyOS Sans SC");
    m_badgeFont = CreateFontW(
        -scale(12, current), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
        L"Segoe UI");
    m_fontDpi = current;
}

void NativeCommandWindow::resizeToContent() {
    if (!m_hwnd) return;
    const int currentDpi = dpi();
    const int width = scale(640, currentDpi);
    const int rows = static_cast<int>((std::min)(m_rows.size(), static_cast<size_t>(kMaxVisibleRows)));
    const int contentRows = rows > 0 ? rows : 1;
    const int height = queryHeight() + contentRows * rowHeight() + scale(6, currentDpi);
    RECT rect{};
    GetWindowRect(m_hwnd, &rect);
    SetWindowPos(m_hwnd, HWND_TOPMOST, rect.left, rect.top, width, height, SWP_NOACTIVATE);
    SetWindowRgn(m_hwnd, CreateRoundRectRgn(0, 0, width + 1, height + 1, scale(16, currentDpi), scale(16, currentDpi)), TRUE);
    const int editHeight = scale(30, currentDpi);
    const int editTop = (queryHeight() - editHeight) / 2;
    if (m_view) {
        SetWindowPos(m_view, nullptr, scale(36, currentDpi), editTop,
                     width - scale(78, currentDpi), editHeight, SWP_NOZORDER);
        InvalidateRect(m_view, nullptr, FALSE);
    }
    InvalidateRect(m_hwnd, nullptr, FALSE);
}

void NativeCommandWindow::show(bool clipboard) {
    m_pasteTarget = GetForegroundWindow();
    m_clipboard = clipboard;
    if (!clipboard) {
        tools3000::search::InstalledAppIndex::instance().warmupAsync();
        prefetchUninstallCommands();
    }
    if (!m_classRegistered) {
        WNDCLASSEXW cls{};
        cls.cbSize = sizeof(cls);
        cls.lpfnWndProc = windowProc;
        cls.hInstance = GetModuleHandleW(nullptr);
        cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        cls.lpszClassName = L"Tools3000_NativeCommand";
        RegisterClassExW(&cls);
        WNDCLASSEXW viewCls{};
        viewCls.cbSize = sizeof(viewCls);
        viewCls.style = CS_DBLCLKS;
        viewCls.lpfnWndProc = viewProc;
        viewCls.hInstance = GetModuleHandleW(nullptr);
        viewCls.hCursor = LoadCursorW(nullptr, IDC_IBEAM);
        viewCls.lpszClassName = L"Tools3000_NativeCommandEditView";
        RegisterClassExW(&viewCls);
        m_classRegistered = true;
    }
    if (!m_hwnd) {
        m_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            L"Tools3000_NativeCommand",
            L"",
            WS_POPUP | WS_CLIPCHILDREN,
            CW_USEDEFAULT, CW_USEDEFAULT, 640, 58,
            nullptr, nullptr, GetModuleHandleW(nullptr), this);
        applyLiquidGlassChrome(m_hwnd);
    }
    ensureFonts();
    armHoverGate();
    const int width = scale(640, dpi());
    const int height = queryHeight();
    POINT cursor{};
    GetCursorPos(&cursor);
    HMONITOR monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    MONITORINFO info{};
    info.cbSize = sizeof(info);
    GetMonitorInfoW(monitor, &info);
    const int x = info.rcWork.left + ((info.rcWork.right - info.rcWork.left) - width) / 2;
    const int y = info.rcWork.top + ((info.rcWork.bottom - info.rcWork.top) - height) / 5;
    // 呼出动画：110ms 透明度渐入 + 8px 上浮（layered 窗口，定时器驱动）
    m_animTargetY = y;
    m_animStart = GetTickCount64();
    m_animating = true;
    m_tookForeground = false;
    m_foregroundTries = 0;
    SetWindowPos(m_hwnd, HWND_TOPMOST, x, y + 8, width, height, SWP_SHOWWINDOW);
    SetLayeredWindowAttributes(m_hwnd, 0, 0, LWA_ALPHA);
    ShowWindow(m_hwnd, SW_SHOW);
    forceForeground(m_hwnd);
    if (belongsToLauncher(GetForegroundWindow(), m_hwnd)) m_tookForeground = true;
    SetTimer(m_hwnd, kShowAnimTimer, 8, nullptr);
    // 重置自研输入状态机（剪贴板模式不清空上次文本，保持原行为）
    if (!clipboard) {
        m_inputText.clear();
        m_undo.clear();
    }
    m_caret = m_anchor = m_inputText.size();
    m_scrollDx = 0;
    m_caretBlinkOn = true;
    m_dragSelecting = false;
    if (m_view) {
        SetFocus(m_view);
        InvalidateRect(m_view, nullptr, FALSE);
    }
    m_shownAt = GetTickCount64();
    SetTimer(m_hwnd, kFocusWatchTimer, 50, nullptr);
    refresh();
}

void NativeCommandWindow::refresh() {
    if (!m_hwnd || m_updating) return;
    const std::string query = wideToUtf8(m_inputText);
    const bool chinese = preferChinese();
    m_selected = 0;

    std::vector<CommandRow> rows;
    auto appendJsonRows = [&](const nlohmann::json& items, const std::string& fallbackAction, bool fileLocation) {
        if (!items.is_array()) return;
        for (const auto& item : items) {
            if (!item.is_object() || rows.size() >= static_cast<size_t>(kMaxVisibleRows)) break;
            // 启动器不展示 .url 网页文档链接（用户明确反馈是噪音），文件搜索仍可通过服务查到
            const std::string pathLowerRaw = item.value("path", std::string{});
            if (pathLowerRaw.size() >= 4 &&
                (pathLowerRaw.ends_with(".url") || pathLowerRaw.ends_with(".URL"))) {
                continue;
            }
            {
                std::string nameLower = item.value("name", std::string{});
                for (char& ch : nameLower) {
                    if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
                }
                std::string queryLower = query;
                for (char& ch : queryLower) {
                    if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
                }
                if (tools3000::search::InstalledAppIndex::shouldHideAppFromLauncher(nameLower, queryLower)) {
                    continue;
                }
            }
            CommandRow row;
            row.title = displayTitle(utf8ToWide(item.value("name", std::string{})));
            if (row.title.empty()) continue;
            row.iconPath = utf8ToWide(item.value("path", std::string{}));
            row.path = item.value("path", std::string{});
            row.action = item.value("linkAction", fallbackAction);
            row.ruleId = item.value("linkRuleId", std::string{});
            row.resultType = item.value("resultType", std::string{});
            if (fileLocation) {
                const std::wstring directory = utf8ToWide(item.value("directory", item.value("path", std::string{})));
                row.subtitle = parentLeaf(directory.empty() ? row.iconPath : directory);
                // shell:AppsFolder\{GUID}\... 条目的父级是裸 GUID，作为副标题很难看，直接隐藏
                if (row.subtitle.size() >= 4 && row.subtitle.front() == L'{' &&
                    row.subtitle.find(L'}') != std::wstring::npos) {
                    row.subtitle.clear();
                }
            }
            rows.push_back(std::move(row));
        }
    };
    if (m_clipboard) {
        const auto page = tools3000::clipboard::ClipboardManager::instance().queryItems(query, "all", 8, 0);
        if (page.is_object() && page.contains("items") && page["items"].is_array()) {
            for (const auto& item : page["items"]) {
                if (!item.is_object() || rows.size() >= static_cast<size_t>(kMaxVisibleRows)) break;
                CommandRow row;
                row.clipId = item.value("id", static_cast<uint64_t>(0));
                row.title = utf8ToWide(item.value("preview", std::string{}));
                if (row.title.empty()) row.title = chinese ? L"(空记录)" : L"(empty)";
                constexpr size_t kPreview = 80;
                if (row.title.size() > kPreview) row.title.erase(kPreview);
                row.action = "paste";
                rows.push_back(std::move(row));
            }
        }
    } else if (query.empty()) {
        const std::string category = launcherDefaultCategory();
        if (category == "file") {
            CommandRow hint;
            hint.iconPath = everythingExe();
            hint.action = hint.iconPath.empty() ? "noop" : "everything";
            hint.title = chinese ? L"输入 file: 或路径，回车交给 Everything"
                                 : L"Type file: or a path, then Enter for Everything";
            rows.push_back(std::move(hint));
        } else if (category == "bookmark") {
            appendJsonRows(tools3000::search::BrowserBookmarkIndex::instance().searchLocalBookmarks(
                "", 8, 0), "open", false);
        } else {
            const auto keys = tools3000::search::LauncherFrecencyStore::instance().topKeys(
                static_cast<size_t>(kMaxVisibleRows));
            const auto recent = tools3000::search::InstalledAppIndex::instance().appsForNormalizedKeys(keys);
            const size_t before = rows.size();
            appendJsonRows(recent, "open", false);
            for (size_t i = before; i < rows.size(); ++i) {
                rows[i].subtitle = chinese ? L"最近打开" : L"Recent";
            }
        }
    } else {
        std::string fileRest;
        std::string serviceQuery;
        bool filesOnly = false;
        bool bothNames = false;
        const bool fileQuery = diskServiceQuery(query, serviceQuery, fileRest, filesOnly, bothNames);
        (void)filesOnly;
        std::string commandRest;
        const bool commandQuery = takeColonPrefix(query, "cmd", commandRest);
        const auto bookmarkParsed = tools3000::search::BrowserBookmarkIndex::parseBookmarkQuery(query);
        const auto appParsed = tools3000::search::InstalledAppIndex::parseAppQuery(query);
        if (fileQuery) {
            m_fileRetryLeft = 0;
            if (m_hwnd) KillTimer(m_hwnd, kFileRetryTimer);
            const std::wstring search = everythingSearchText(query, serviceQuery, fileRest, bothNames);
            const std::wstring exe = everythingExe();
            const bool installed = !exe.empty();
            CommandRow hint;
            hint.iconPath = exe;
            hint.path = wideToUtf8(search);
            hint.action = installed ? "everything" : "noop";
            if (!installed) {
                hint.title = chinese ? L"未找到 Everything" : L"Everything is not installed";
            } else if (search.empty()) {
                hint.title = chinese ? L"打开 Everything" : L"Open Everything";
            } else {
                hint.title = (chinese ? L"在 Everything 中搜索 " : L"Search in Everything: ") + search;
            }
            rows.push_back(std::move(hint));
        } else if (commandQuery) {
            appendJsonRows(tools3000::search::SystemCommandCatalog::searchCommandsToJson(
                commandRest, 8, true, chinese), "open", false);
        } else if (bookmarkParsed.isExplicitBookmarkQuery) {
            appendJsonRows(tools3000::search::BrowserBookmarkIndex::instance().searchLocalBookmarks(
                bookmarkParsed.cleanQuery, 8, 1), "open", false);
        } else {
            nlohmann::json shortcut;
            const bool hasShortcut = !appParsed.isExplicitAppQuery &&
                tools3000::search::tryBuildShortcutResults(query, chinese, shortcut) && shortcut.is_array();
            if (hasShortcut) {
                appendJsonRows(shortcut, "open", false);
            } else if (launcherDefaultCategory() == "file" && !appParsed.isExplicitAppQuery) {
                const std::wstring search = utf8ToWide(query);
                const std::wstring exe = everythingExe();
                CommandRow hint;
                hint.iconPath = exe;
                hint.path = query;
                hint.action = exe.empty() ? "noop" : "everything";
                hint.title = exe.empty()
                    ? (chinese ? L"未找到 Everything" : L"Everything is not installed")
                    : ((chinese ? L"在 Everything 中搜索 " : L"Search in Everything: ") + search);
                rows.push_back(std::move(hint));
            } else if (launcherDefaultCategory() == "bookmark" && !appParsed.isExplicitAppQuery) {
                appendJsonRows(tools3000::search::BrowserBookmarkIndex::instance().searchLocalBookmarks(
                    query, 8, 1), "open", false);
            } else {
                auto apps = tools3000::search::InstalledAppIndex::instance().searchLocalApps(
                    appParsed.isExplicitAppQuery ? appParsed.cleanQuery : query, 24, false,
                    launcherPinyinEnabled());
                tools3000::search::LauncherFrecencyStore::instance().applyToResults(apps);
                if (apps.is_array()) {
                    std::sort(apps.begin(), apps.end(), [](const nlohmann::json& a, const nlohmann::json& b) {
                        const bool exactA = a.value("exactAliasMatch", false);
                        const bool exactB = b.value("exactAliasMatch", false);
                        if (exactA != exactB) return exactA > exactB;
                        const double boostA = (std::min)(40.0, a.value("frecencyScore", 0.0) / 200.0);
                        const double boostB = (std::min)(40.0, b.value("frecencyScore", 0.0) / 200.0);
                        return a.value("launcherScore", 0) + boostA > b.value("launcherScore", 0) + boostB;
                    });
                }
                appendJsonRows(apps, "open", false);
                if (launcherDefaultCategory() == "all" && !appParsed.isExplicitAppQuery) {
                    appendJsonRows(tools3000::search::BrowserBookmarkIndex::instance().searchLocalBookmarks(
                        query, 8, 1), "open", false);
                }
                std::string queryLower = query;
                for (char& ch : queryLower) {
                    if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
                }
                if (!rows.empty() &&
                    tools3000::search::InstalledAppIndex::queryRequestsUninstall(queryLower)) {
                    const std::wstring& appName = rows.front().title;
                    const std::wstring appNameLower = lowerWide(appName);
                    const bool alreadyUninstall = appNameLower.rfind(L"卸载", 0) == 0 ||
                        appNameLower.rfind(L"uninstall", 0) == 0;
                    const bool exactTitle = lowerWide(m_inputText) == appNameLower;
                    const std::wstring command = (alreadyUninstall || !exactTitle)
                        ? std::wstring{}
                        : findUninstallCommand(appName);
                    if (!command.empty() && rows.size() < static_cast<size_t>(kMaxVisibleRows)) {
                        CommandRow uninstall;
                        uninstall.title = (chinese ? L"卸载" : L"Uninstall ") + appName;
                        uninstall.iconPath = rows.front().iconPath;
                        uninstall.path = wideToUtf8(command);
                        uninstall.action = "uninstall";
                        uninstall.resultType = "app";
                        rows.insert(rows.begin() + 1, std::move(uninstall));
                    }
                }
            }
        }
    }

    m_rows = std::move(rows);
    if (m_selected >= static_cast<int>(m_rows.size())) m_selected = 0;
    // 查询刷新后仍默认第一项；静止光标下的行不能立刻抢走选中。
    armHoverGate();
    resizeToContent();
}

void NativeCommandWindow::setSelection(int index) {
    if (m_rows.empty()) {
        m_selected = 0;
        return;
    }
    if (index < 0) index = 0;
    if (index >= static_cast<int>(m_rows.size())) index = static_cast<int>(m_rows.size()) - 1;
    if (index == m_selected) return;
    m_selected = index;
    if (m_hwnd) InvalidateRect(m_hwnd, nullptr, FALSE);
}

void NativeCommandWindow::moveSelection(int delta) {
    if (m_rows.empty()) return;
    int index = m_selected;
    if (index < 0) index = 0;
    setSelection(index + delta);
}

void NativeCommandWindow::openLegacySearch() {
    const std::wstring search = m_inputText;
    if (!openEverything(search)) return;
    hide();
}

void NativeCommandWindow::activateIndex(int index) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    const CommandRow row = m_rows[static_cast<size_t>(index)];
    if (row.action == "noop") return;
    if (!row.path.empty() && row.action != "everything" && row.action != "paste" &&
        row.action != "uninstall") {
        tools3000::search::LauncherFrecencyStore::instance().recordRun(row.path);
    }
    const HWND target = m_pasteTarget;
    const bool oneShot = (GetKeyState(VK_MENU) & 0x8000) != 0;
    hide();

    if (row.action == "legacy" || row.action == "everything") {
        tools3000::core::FeatureUsage::note("search.everything");
        openEverything(utf8ToWide(row.path));
        return;
    }
    if (row.action == "paste") {
        if (target && IsWindow(target)) SetForegroundWindow(target);
        const bool ok = tools3000::clipboard::ClipboardManager::instance().activateItem(
            row.clipId, false, true, target);
        if (ok && oneShot) {
            tools3000::clipboard::ClipboardManager::instance().deleteItem(row.clipId);
        }
        return;
    }
    if (row.action == "uninstall") {
        tools3000::core::FeatureUsage::note("search.uninstall");
        runCommandLine(utf8ToWide(row.path));
        return;
    }
    tools3000::core::FeatureUsage::note("search.open");
    if (row.resultType == "download" || row.action == "download") {
        tools3000::search::addGhostDownload(row.path);
        return;
    }
    if (row.action == "browser" || row.action == "search" || row.action == "app" ||
        row.action == "copy" || row.action == "mail") {
        tools3000::search::openLinkRule(row.path, row.action == "search" ? "browser" : row.action, row.ruleId);
        return;
    }
    openPath(row.path);
}

void NativeCommandWindow::activateSelection() {
    activateIndex(m_selected);
}

void NativeCommandWindow::paint(HDC dc, const RECT& client) {
    const int currentDpi = dpi();
    uiGlass().begin(dc, client);
    uiGlass().gradientV(client, UiGlassTokens::BgTop, UiGlassTokens::BgBottom);
    uiGlass().windowRim(client, static_cast<float>(scale(16, currentDpi)));

    RECT searchRc{scale(10, currentDpi), scale(10, currentDpi),
                  client.right - scale(10, currentDpi), queryHeight() - scale(8, currentDpi)};
    uiGlass().field(searchRc, 8.0f);
    uiGlass().searchGlyph(searchRc.left + scale(16, currentDpi),
                          (searchRc.top + searchRc.bottom) / 2, kMuted);

    if (!m_rows.empty()) {
        uiGlass().hairlineH(scale(18, currentDpi), client.right - scale(18, currentDpi),
                            queryHeight(), UiGlassTokens::Bg);
    }

    const int rowH = rowHeight();
    const int visible = static_cast<int>((std::min)(m_rows.size(), static_cast<size_t>(kMaxVisibleRows)));
    for (int i = 0; i < visible; ++i) {
        RECT rowRect{scale(8, currentDpi), queryHeight() + i * rowH + scale(2, currentDpi),
                     client.right - scale(8, currentDpi),
                     queryHeight() + (i + 1) * rowH - scale(2, currentDpi)};
        if (i == m_selected) {
            uiGlass().selectedRow(rowRect, 6.0f);
        } else if (i > 0 && i != m_selected + 1) {
            uiGlass().hairlineH(scale(52, currentDpi), client.right - scale(16, currentDpi),
                                queryHeight() + i * rowH, UiGlassTokens::Bg);
        }
        if (i < 9) {
            RECT badgeRc{client.right - scale(62, currentDpi),
                         rowRect.top + (rowRect.bottom - rowRect.top - scale(18, currentDpi)) / 2,
                         client.right - scale(14, currentDpi),
                         rowRect.top + (rowRect.bottom - rowRect.top + scale(18, currentDpi)) / 2};
            uiGlass().glass(badgeRc, static_cast<float>(scale(8, currentDpi)),
                            i == m_selected ? RGB(72, 72, 80) : RGB(58, 58, 64), false);
        }
    }
    uiGlass().end();

    SetBkMode(dc, TRANSPARENT);
        const int iconSize = scale(26, currentDpi);
    for (int i = 0; i < visible; ++i) {
        const auto& row = m_rows[static_cast<size_t>(i)];
        RECT rowRect{0, queryHeight() + i * rowH, client.right, queryHeight() + (i + 1) * rowH};

        const int iconX = scale(16, currentDpi);
        const int iconY = rowRect.top + (rowH - iconSize) / 2;
        HICON icon = iconForPath(row.iconPath);
        if (icon) {
            DrawIconEx(dc, iconX, iconY, icon, iconSize, iconSize, 0, nullptr, DI_NORMAL);
        }

        RECT titleRect{
            icon ? iconX + iconSize + scale(12, currentDpi) : scale(18, currentDpi),
            rowRect.top,
            client.right - scale(70, currentDpi),
            rowRect.bottom
        };
        if (!row.subtitle.empty()) titleRect.bottom -= scale(16, currentDpi);
        if (!mixedText().draw(dc, titleRect, row.title.c_str(), -1, scale(18, currentDpi),
                              kText, false, -1, -1, false, true)) {
            SetTextColor(dc, kText);
            SelectObject(dc, m_font);
            DrawTextW(dc, row.title.c_str(), -1, &titleRect,
                      DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        if (!row.subtitle.empty()) {
            RECT subRect = titleRect;
            subRect.top = titleRect.bottom - scale(2, currentDpi);
            subRect.bottom = rowRect.bottom - scale(4, currentDpi);
            if (!mixedText().draw(dc, subRect, row.subtitle.c_str(), -1, scale(13, currentDpi),
                                  kMuted, false, -1, -1, false, true)) {
                SetTextColor(dc, kMuted);
                SelectObject(dc, m_badgeFont);
                DrawTextW(dc, row.subtitle.c_str(), -1, &subRect,
                          DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            }
        }

        if (i < 9) {
            wchar_t badge[8]{};
            swprintf_s(badge, L"Alt+%d", i + 1);
            RECT badgeRect{
                client.right - scale(62, currentDpi),
                rowRect.top,
                client.right - scale(14, currentDpi),
                rowRect.bottom
            };
            const COLORREF badgeColor = (i == m_selected) ? kText : kMuted;
            uiText().draw(dc, badgeRect, badge, scale(11, currentDpi), badgeColor, false, false, true);
        }
    }
    if (m_rows.empty()) {
        RECT emptyRc{scale(18, currentDpi), queryHeight() + scale(8, currentDpi),
                     client.right - scale(18, currentDpi), queryHeight() + rowHeight()};
        const wchar_t* emptyText = preferChinese() ? L"没有匹配的结果" : L"No matching results";
        if (!mixedText().draw(dc, emptyRc, emptyText, -1, scale(15, currentDpi),
                              kMuted, false, -1, -1, false, true)) {
            SetTextColor(dc, kMuted);
            DrawTextW(dc, emptyText, -1, &emptyRc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
    }
}

// ── 自研单行输入状态机：无原生 EDIT，杜绝一切原生上屏竞态 ─────────────────────

void NativeCommandWindow::invalidateView() {
    if (m_view) InvalidateRect(m_view, nullptr, FALSE);
}

bool NativeCommandWindow::hasInputSelection() const {
    return m_anchor != m_caret;
}

void NativeCommandWindow::commitInputText(std::wstring text, size_t caretPos) {
    if (text.size() > kMaxInputChars) text.resize(kMaxInputChars);
    m_undo.emplace_back(m_inputText, m_caret);
    if (m_undo.size() > 64) m_undo.erase(m_undo.begin());
    m_inputText = std::move(text);
    m_composition.clear();
    caretPos = (std::min)(caretPos, m_inputText.size());
    m_caret = m_anchor = caretPos;
    m_caretBlinkOn = true;
    ensureInputCaretVisible();
    invalidateView();
    refresh();
}

void NativeCommandWindow::insertInputText(const std::wstring& text) {
    const size_t selBegin = (std::min)(m_anchor, m_caret);
    const size_t selEnd = (std::max)(m_anchor, m_caret);
    std::wstring next(m_inputText);
    next.replace(selBegin, selEnd - selBegin, text);
    commitInputText(std::move(next), selBegin + text.size());
}

bool NativeCommandWindow::deleteInputSelection() {
    if (!hasInputSelection()) return false;
    const size_t selBegin = (std::min)(m_anchor, m_caret);
    const size_t selEnd = (std::max)(m_anchor, m_caret);
    std::wstring next(m_inputText);
    next.erase(selBegin, selEnd - selBegin);
    commitInputText(std::move(next), selBegin);
    return true;
}

void NativeCommandWindow::moveInputCaret(size_t pos, bool extend) {
    m_caret = (std::min)(pos, m_inputText.size());
    if (!extend) m_anchor = m_caret;
    m_caretBlinkOn = true;
    ensureInputCaretVisible();
    invalidateView();
}

void NativeCommandWindow::ensureInputCaretVisible() {
    if (!m_view) return;
    HDC dc = GetDC(m_view);
    if (!dc) return;
    RECT rc{};
    GetClientRect(m_view, &rc);
    std::vector<int> edges;
    int height = 0;
    if (mixedText().layout(dc, m_inputText, scale(18, dpi()), edges, height) && !edges.empty()) {
        const int caretX = edges[(std::min)(m_caret, edges.size() - 1)];
        const int span = rc.right - scale(4, dpi());
        if (caretX + m_scrollDx > span) m_scrollDx = span - caretX;
        if (caretX + m_scrollDx < 0) m_scrollDx = -caretX;
        if (m_scrollDx > 0) m_scrollDx = 0;
    }
    ReleaseDC(m_view, dc);
    placeInputImeWindow();
}

void NativeCommandWindow::placeInputImeWindow() {
    // ImmSetCandidateWindow / ImmSetCompositionWindow 会同步再发 WM_IME_NOTIFY。
    // 通知里如果再进来，MSCTF 会把窗口过程递归到栈溢出，表现为 Alt+Space 闪一下进程没了。
    if (!m_view || GetFocus() != m_view || m_placingIme) return;
    m_placingIme = true;
    const int margin = scale(2, dpi());
    int caretX = margin + m_scrollDx;
    int lineHeight = scale(22, dpi());
    if (HDC dc = GetDC(m_view)) {
        std::vector<int> edges;
        int height = 0;
        if (mixedText().layout(dc, m_inputText, scale(18, dpi()), edges, height) && !edges.empty()) {
            const size_t index = (std::min)(m_caret, edges.size() - 1);
            caretX = margin + m_scrollDx + edges[index];
            if (height > 0) lineHeight = height;
        }
        ReleaseDC(m_view, dc);
    }
    RECT client{};
    GetClientRect(m_view, &client);
    const int caretTop = (std::max)(0, (static_cast<int>(client.bottom) - lineHeight) / 2);
    const POINT caretPoint{caretX, caretTop + lineHeight};
    SetCaretPos(caretX, caretTop);

    HIMC context = ImmGetContext(m_view);
    if (context) {
        COMPOSITIONFORM composition{};
        composition.dwStyle = CFS_POINT;
        composition.ptCurrentPos = caretPoint;
        ImmSetCompositionWindow(context, &composition);

        CANDIDATEFORM candidate{};
        candidate.dwIndex = 0;
        candidate.dwStyle = CFS_EXCLUDE;
        candidate.ptCurrentPos = caretPoint;
        candidate.rcArea = RECT{0, 0, client.right, client.bottom};
        ImmSetCandidateWindow(context, &candidate);
        ImmReleaseContext(m_view, context);
    }
    m_placingIme = false;
}

size_t NativeCommandWindow::inputIndexFromPoint(int x) {
    if (!m_view) return m_caret;
    HDC dc = GetDC(m_view);
    if (!dc) return m_caret;
    std::vector<int> edges;
    int height = 0;
    size_t result = m_inputText.size();
    if (mixedText().layout(dc, m_inputText, scale(18, dpi()), edges, height) && edges.size() >= 2) {
        const int rel = x - (scale(2, dpi()) + m_scrollDx);
        result = 0;
        if (rel > 0) {
            result = edges.size() - 1;
            for (size_t i = 0; i + 1 < edges.size(); ++i) {
                if (rel < (edges[i] + edges[i + 1]) / 2) {
                    result = i;
                    break;
                }
            }
        }
    }
    ReleaseDC(m_view, dc);
    return result;
}

void NativeCommandWindow::selectInputWordAt(size_t index) {
    if (m_inputText.empty()) return;
    index = (std::min)(index, m_inputText.size() - 1);
    auto isWordChar = [](wchar_t ch) {
        return ch == L'_' || (ch >= L'0' && ch <= L'9') ||
               (ch >= L'a' && ch <= L'z') || (ch >= L'A' && ch <= L'Z');
    };
    size_t begin = index;
    size_t end = index + 1;
    if (isWordChar(m_inputText[index])) {
        while (begin > 0 && isWordChar(m_inputText[begin - 1])) --begin;
        while (end < m_inputText.size() && isWordChar(m_inputText[end])) ++end;
    }
    m_anchor = begin;
    m_caret = end;
    m_caretBlinkOn = true;
    ensureInputCaretVisible();
    invalidateView();
}

namespace {

bool isWordCharW(wchar_t ch) {
    return ch == L'_' || (ch >= L'0' && ch <= L'9') ||
           (ch >= L'a' && ch <= L'z') || (ch >= L'A' && ch <= L'Z');
}

size_t wordLeftOf(const std::wstring& text, size_t pos) {
    while (pos > 0 && !isWordCharW(text[pos - 1])) --pos;
    while (pos > 0 && isWordCharW(text[pos - 1])) --pos;
    return pos;
}

size_t wordRightOf(const std::wstring& text, size_t pos) {
    while (pos < text.size() && !isWordCharW(text[pos])) ++pos;
    while (pos < text.size() && isWordCharW(text[pos])) ++pos;
    return pos;
}

void copyTextToClipboard(HWND owner, const std::wstring& text) {
    if (text.empty() || !OpenClipboard(owner)) return;
    EmptyClipboard();
    const SIZE_T bytes = (text.size() + 1) * sizeof(wchar_t);
    HGLOBAL handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if (handle) {
        void* ptr = GlobalLock(handle);
        if (ptr) {
            memcpy(ptr, text.c_str(), bytes);
            GlobalUnlock(handle);
            SetClipboardData(CF_UNICODETEXT, handle);
            handle = nullptr;
        }
        if (handle) GlobalFree(handle);
    }
    CloseClipboard();
}

std::wstring textFromClipboard(HWND owner) {
    std::wstring out;
    if (!OpenClipboard(owner)) return out;
    if (HANDLE handle = GetClipboardData(CF_UNICODETEXT)) {
        if (const wchar_t* ptr = static_cast<const wchar_t*>(GlobalLock(handle))) {
            out = ptr;
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    for (wchar_t& ch : out) {
        if (ch == L'\r' || ch == L'\n') ch = L' ';
    }
    return out;
}

}  // namespace

LRESULT CALLBACK NativeCommandWindow::viewProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    auto* self = reinterpret_cast<NativeCommandWindow*>(GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA));
    if (!self) return DefWindowProcW(hwnd, msg, wParam, lParam);

    switch (msg) {
    case WM_ERASEBKGND:
        return 1;

    case WM_SETFOCUS:
        self->m_caretBlinkOn = true;
        CreateCaret(hwnd, nullptr, 1, scale(18, self->dpi()));
        HideCaret(hwnd);
        SetTimer(hwnd, kCaretBlinkTimer, 530, nullptr);
        self->placeInputImeWindow();
        self->invalidateView();
        return 0;
    case WM_KILLFOCUS:
        KillTimer(hwnd, kCaretBlinkTimer);
        DestroyCaret();
        self->invalidateView();
        return 0;
    case WM_TIMER:
        if (wParam == kCaretBlinkTimer) {
            self->m_caretBlinkOn = !self->m_caretBlinkOn;
            self->invalidateView();
            return 0;
        }
        break;

    case WM_CHAR: {
        const wchar_t ch = static_cast<wchar_t>(wParam);
        if (ch >= 0x20 && ch != 0x7F) {
            self->insertInputText(std::wstring(1, ch));
        }
        return 0;
    }

    case WM_KEYDOWN:
    case WM_SYSKEYDOWN: {
        const bool alt = (GetKeyState(VK_MENU) & 0x8000) != 0;
        const bool ctrl = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
        const bool shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
        if (alt && !ctrl && wParam >= '1' && wParam <= '9') {
            self->activateIndex(static_cast<int>(wParam - '1'));
            return 0;
        }
        if (msg == WM_SYSKEYDOWN) return 0;  // 其余 Alt 组合吞掉，避免系统蜂鸣
        switch (wParam) {
        case VK_DOWN: self->moveSelection(1); return 0;
        case VK_UP: self->moveSelection(-1); return 0;
        case VK_ESCAPE: self->hide(); return 0;
        case VK_RETURN:
            if (ctrl && !self->m_clipboard) self->openLegacySearch();
            else self->activateSelection();
            return 0;
        case VK_LEFT: {
            size_t pos;
            if (ctrl) pos = wordLeftOf(self->m_inputText, self->m_caret);
            else if (!shift && self->hasInputSelection()) pos = (std::min)(self->m_anchor, self->m_caret);
            else pos = self->m_caret > 0 ? self->m_caret - 1 : 0;
            self->moveInputCaret(pos, shift);
            return 0;
        }
        case VK_RIGHT: {
            size_t pos;
            if (ctrl) pos = wordRightOf(self->m_inputText, self->m_caret);
            else if (!shift && self->hasInputSelection()) pos = (std::max)(self->m_anchor, self->m_caret);
            else pos = self->m_caret + 1;
            self->moveInputCaret(pos, shift);
            return 0;
        }
        case VK_HOME: self->moveInputCaret(0, shift); return 0;
        case VK_END: self->moveInputCaret(self->m_inputText.size(), shift); return 0;
        case VK_BACK:
            if (self->deleteInputSelection()) return 0;
            if (self->m_caret > 0) {
                const size_t from = ctrl ? wordLeftOf(self->m_inputText, self->m_caret)
                                         : self->m_caret - 1;
                std::wstring next(self->m_inputText);
                next.erase(from, self->m_caret - from);
                self->commitInputText(std::move(next), from);
            }
            return 0;
        case VK_DELETE:
            if (self->deleteInputSelection()) return 0;
            if (self->m_caret < self->m_inputText.size()) {
                const size_t to = ctrl ? wordRightOf(self->m_inputText, self->m_caret)
                                       : self->m_caret + 1;
                std::wstring next(self->m_inputText);
                next.erase(self->m_caret, to - self->m_caret);
                self->commitInputText(std::move(next), self->m_caret);
            }
            return 0;
        case 'A':
            if (ctrl) {
                self->m_anchor = 0;
                self->moveInputCaret(self->m_inputText.size(), true);
                return 0;
            }
            break;
        case 'C':
            if (ctrl) {
                if (self->hasInputSelection()) {
                    const size_t b = (std::min)(self->m_anchor, self->m_caret);
                    const size_t e = (std::max)(self->m_anchor, self->m_caret);
                    copyTextToClipboard(self->m_hwnd, self->m_inputText.substr(b, e - b));
                }
                return 0;
            }
            break;
        case 'X':
            if (ctrl) {
                if (self->hasInputSelection()) {
                    const size_t b = (std::min)(self->m_anchor, self->m_caret);
                    const size_t e = (std::max)(self->m_anchor, self->m_caret);
                    copyTextToClipboard(self->m_hwnd, self->m_inputText.substr(b, e - b));
                    self->deleteInputSelection();
                }
                return 0;
            }
            break;
        case 'V':
            if (ctrl) {
                const std::wstring clip = textFromClipboard(self->m_hwnd);
                if (!clip.empty()) self->insertInputText(clip);
                return 0;
            }
            break;
        case 'Z':
            if (ctrl) {
                if (!self->m_undo.empty()) {
                    const auto entry = self->m_undo.back();
                    self->m_undo.pop_back();
                    self->m_inputText = entry.first;
                    const size_t pos = (std::min)(entry.second, self->m_inputText.size());
                    self->m_caret = self->m_anchor = pos;
                    self->m_caretBlinkOn = true;
                    self->ensureInputCaretVisible();
                    self->invalidateView();
                    self->refresh();
                }
                return 0;
            }
            break;
        default:
            break;
        }
        return 0;
    }

    case WM_LBUTTONDOWN: {
        SetFocus(hwnd);
        const size_t idx = self->inputIndexFromPoint(GET_X_LPARAM(lParam));
        if ((GetKeyState(VK_SHIFT) & 0x8000) == 0) self->m_anchor = idx;
        self->m_caret = idx;
        self->m_dragSelecting = true;
        SetCapture(hwnd);
        self->m_caretBlinkOn = true;
        self->ensureInputCaretVisible();
        self->invalidateView();
        return 0;
    }
    case WM_MOUSEMOVE:
        if (self->m_dragSelecting) {
            self->m_caret = self->inputIndexFromPoint(GET_X_LPARAM(lParam));
            self->ensureInputCaretVisible();
            self->invalidateView();
        }
        return 0;
    case WM_LBUTTONUP:
        if (self->m_dragSelecting) {
            self->m_dragSelecting = false;
            ReleaseCapture();
        }
        return 0;
    case WM_LBUTTONDBLCLK:
        self->selectInputWordAt(self->inputIndexFromPoint(GET_X_LPARAM(lParam)));
        return 0;
    case WM_MOUSEWHEEL:
        self->moveSelection(GET_WHEEL_DELTA_WPARAM(wParam) > 0 ? -1 : 1);
        return 0;

    case WM_IME_SETCONTEXT:
        lParam &= ~static_cast<LPARAM>(ISC_SHOWUICOMPOSITIONWINDOW);
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    case WM_IME_STARTCOMPOSITION:
        self->placeInputImeWindow();
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    case WM_IME_COMPOSITION: {
        self->placeInputImeWindow();
        HIMC imc = ImmGetContext(hwnd);
        if (!imc) return 0;
        if (lParam & GCS_COMPSTR) {
            const LONG bytes = ImmGetCompositionStringW(imc, GCS_COMPSTR, nullptr, 0);
            if (bytes > 0) {
                self->m_composition.assign(static_cast<size_t>(bytes) / sizeof(wchar_t), L'\0');
                ImmGetCompositionStringW(imc, GCS_COMPSTR, self->m_composition.data(), static_cast<DWORD>(bytes));
            } else {
                self->m_composition.clear();
            }
            self->invalidateView();
        }
        if (lParam & GCS_RESULTSTR) {
            self->m_composition.clear();
            const LONG bytes = ImmGetCompositionStringW(imc, GCS_RESULTSTR, nullptr, 0);
            if (bytes > 0) {
                std::wstring result(static_cast<size_t>(bytes) / sizeof(wchar_t), L'\0');
                ImmGetCompositionStringW(imc, GCS_RESULTSTR, result.data(), static_cast<DWORD>(bytes));
                self->insertInputText(result);
            } else {
                self->invalidateView();
            }
        }
        ImmReleaseContext(hwnd, imc);
        return 0;
    }
    case WM_IME_ENDCOMPOSITION:
        self->m_composition.clear();
        self->invalidateView();
        return 0;
    case WM_IME_NOTIFY:
        if (wParam == IMN_OPENCANDIDATE || wParam == IMN_CHANGECANDIDATE ||
            wParam == IMN_SETCANDIDATEPOS) {
            self->placeInputImeWindow();
        }
        return 0;

    case WM_PAINT: {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(hwnd, &ps);
        RECT rc{};
        GetClientRect(hwnd, &rc);
        HDC memory = CreateCompatibleDC(dc);
        HBITMAP bitmap = CreateCompatibleBitmap(dc, rc.right, rc.bottom);
        HGDIOBJ old = SelectObject(memory, bitmap);
        HBRUSH background = CreateSolidBrush(UiGlassTokens::Field);
        FillRect(memory, &rc, background);
        DeleteObject(background);
        rc.left += scale(2, self->dpi());

        const int bodyPx = scale(18, self->dpi());
        const bool focused = GetFocus() == hwnd;
        bool painted = false;
        std::wstring display = self->m_inputText;
        size_t displayCaret = self->m_caret;
        if (!self->m_composition.empty()) {
            const size_t insertAt = (std::min)(self->m_caret, display.size());
            display.insert(insertAt, self->m_composition);
            displayCaret = insertAt + self->m_composition.size();
        }
        if (display.empty()) {
            // 空态只画占位符，不叠光标
            const wchar_t* placeholder = self->m_clipboard
                ? (preferChinese() ? L"搜索剪贴板" : L"Search clipboard")
                : (preferChinese() ? L"搜索应用" : L"Search apps");
            painted = mixedText().draw(memory, rc, placeholder, -1, bodyPx,
                                       kMuted, false, -1, -1, false, false);
        } else {
            const int selBegin = self->m_composition.empty()
                ? static_cast<int>((std::min)(self->m_anchor, self->m_caret))
                : static_cast<int>(displayCaret);
            const int selEnd = self->m_composition.empty()
                ? static_cast<int>((std::max)(self->m_anchor, self->m_caret))
                : static_cast<int>(displayCaret);
            const bool drawCaret = focused && self->m_caretBlinkOn;
            painted = mixedText().draw(
                memory, rc, display.c_str(), static_cast<int>(display.size()),
                bodyPx, kText, false, selBegin, selEnd, drawCaret, false, self->m_scrollDx,
                static_cast<int>(displayCaret));
        }
        if (!painted) {
            SetTextColor(memory, display.empty() ? kMuted : kText);
            SetBkMode(memory, TRANSPARENT);
            SelectObject(memory, self->m_font);
            DrawTextW(memory,
                      display.empty()
                          ? (self->m_clipboard ? L"搜索剪贴板" : L"搜索应用")
                          : display.c_str(),
                      -1, &rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        BitBlt(dc, 0, 0, rc.right, rc.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(hwnd, &ps);
        return 0;
    }

    default:
        break;
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

LRESULT NativeCommandWindow::handleMessage(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    switch (msg) {
    case WM_CREATE: {
        m_brush = CreateSolidBrush(kBackground);
        ensureFonts();
        // 唯一的输入/绘制窗口：自研单行输入状态机，无原生 EDIT 控件
        m_view = CreateWindowExW(
            0,
            L"Tools3000_NativeCommandEditView",
            L"",
            WS_CHILD | WS_VISIBLE,
            36, 13, 520, 30, hwnd, nullptr,
            GetModuleHandleW(nullptr), nullptr);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(hwnd, &ps);
        RECT client{};
        GetClientRect(hwnd, &client);
        HDC memory = CreateCompatibleDC(dc);
        HBITMAP bitmap = CreateCompatibleBitmap(dc, client.right, client.bottom);
        HGDIOBJ old = SelectObject(memory, bitmap);
        paint(memory, client);
        BitBlt(dc, 0, 0, client.right, client.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_MOUSEMOVE: {
        if (!hoverMovedEnough()) return 0;
        const int index = rowAtPoint(HIWORD(lParam));
        if (index >= 0) setSelection(index);
        return 0;
    }
    case WM_LBUTTONUP: {
        const int index = rowAtPoint(HIWORD(lParam));
        if (index >= 0) {
            setSelection(index);
            activateSelection();
        }
        return 0;
    }
    case WM_KEYDOWN:
        if (wParam == VK_ESCAPE) {
            hide();
            return 0;
        }
        if (wParam == VK_RETURN) {
            activateSelection();
            return 0;
        }
        // 焦点落在窗口框架时方向键/快捷键也要可用
        if (wParam == VK_DOWN) {
            moveSelection(1);
            return 0;
        }
        if (wParam == VK_UP) {
            moveSelection(-1);
            return 0;
        }
        if ((GetKeyState(VK_MENU) & 0x8000) != 0 && wParam >= '1' && wParam <= '9') {
            activateIndex(static_cast<int>(wParam - '1'));
            return 0;
        }
        return 0;
    case WM_SYSKEYDOWN:
        if (wParam >= '1' && wParam <= '9' && (GetKeyState(VK_MENU) & 0x8000) != 0) {
            activateIndex(static_cast<int>(wParam - '1'));
        }
        return 0;
    case WM_MOUSEWHEEL:
        moveSelection(GET_WHEEL_DELTA_WPARAM(wParam) > 0 ? -1 : 1);
        return 0;
    case WM_ACTIVATE:
        if (LOWORD(wParam) != WA_INACTIVE) m_tookForeground = true;
        if (LOWORD(wParam) == WA_INACTIVE) {
            const HWND other = reinterpret_cast<HWND>(lParam);
            const bool justShown = GetTickCount64() - m_shownAt < 250;
            if (!justShown && launcherHideOnBlur() && !belongsToLauncher(other, m_hwnd) &&
                !isInputMethodWindow(other) && !isTextInputHost(other)) {
                hide();
            }
        }
        return 0;
    case WM_ACTIVATEAPP:
        if (wParam == FALSE && GetTickCount64() - m_shownAt >= 250) {
            const HWND foreground = GetForegroundWindow();
            if (launcherHideOnBlur() && !isInputMethodWindow(foreground) && !isTextInputHost(foreground) &&
                !belongsToLauncher(foreground, m_hwnd)) {
                hide();
            }
        }
        return 0;
    case WM_TIMER:
        if (wParam == kShowAnimTimer) {
            const uint64_t elapsed = GetTickCount64() - m_animStart;
            const double p = (std::min)(1.0, static_cast<double>(elapsed) / kShowAnimMs);
            const double inv = 1.0 - p;
            const double ease = 1.0 - inv * inv * inv;
            RECT rect{};
            GetWindowRect(m_hwnd, &rect);
            const int yOff = static_cast<int>(kShowAnimOffset * inv * inv * inv + 0.5);
            SetWindowPos(m_hwnd, HWND_TOPMOST, rect.left, m_animTargetY + yOff, 0, 0,
                         SWP_NOSIZE | SWP_NOACTIVATE);
            SetLayeredWindowAttributes(m_hwnd, 0,
                static_cast<BYTE>(255.0 * ease + 0.5), LWA_ALPHA);
            if (p >= 1.0) {
                m_animating = false;
                KillTimer(m_hwnd, kShowAnimTimer);
                SetLayeredWindowAttributes(m_hwnd, 0, 255, LWA_ALPHA);
            }
            return 0;
        }
        if (wParam == kFileRetryTimer) {
            if (m_fileRetryLeft > 0 && IsWindowVisible(m_hwnd)) {
                --m_fileRetryLeft;
                refresh();
            } else {
                KillTimer(m_hwnd, kFileRetryTimer);
            }
            return 0;
        }
        if (wParam == kFocusWatchTimer && IsWindowVisible(m_hwnd) &&
            GetTickCount64() - m_shownAt >= 250) {
            if (!m_tookForeground) {
                // 抢不到前台就停，不要每 50ms 再附着一次别人的线程。
                // 这时不能按「已经离开搜索框」来关，否则又会闪一下消失。
                if (m_foregroundTries < 8) {
                    ++m_foregroundTries;
                    forceForeground(m_hwnd);
                    if (m_view) SetFocus(m_view);
                    if (belongsToLauncher(GetForegroundWindow(), m_hwnd)) m_tookForeground = true;
                }
                bool clickedOutside = false;
                if ((GetAsyncKeyState(VK_LBUTTON) & 0x8000) || (GetAsyncKeyState(VK_RBUTTON) & 0x8000)) {
                    POINT cursor{};
                    GetCursorPos(&cursor);
                    clickedOutside = !belongsToLauncher(WindowFromPoint(cursor), m_hwnd);
                }
                if (clickedOutside && launcherHideOnBlur()) hide();
                return 0;
            }
            // 已经在前台就停掉 50ms 轮询。点外面关掉交给 WM_ACTIVATE，不再每秒叫醒二十次。
            KillTimer(m_hwnd, kFocusWatchTimer);
        }
        return 0;
    case WM_DPICHANGED:
        ensureFonts();
        resizeToContent();
        return 0;
    case WM_CLOSE:
        hide();
        return 0;
    case WM_DESTROY:
        if (m_font) DeleteObject(m_font);
        if (m_badgeFont) DeleteObject(m_badgeFont);
        if (m_brush) DeleteObject(m_brush);
        m_font = nullptr;
        m_badgeFont = nullptr;
        m_brush = nullptr;
        m_hwnd = nullptr;
        m_view = nullptr;
        return 0;
    default:
        break;
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

LRESULT CALLBACK NativeCommandWindow::windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    NativeCommandWindow* self = nullptr;
    if (msg == WM_NCCREATE) {
        auto* create = reinterpret_cast<CREATESTRUCTW*>(lParam);
        self = static_cast<NativeCommandWindow*>(create->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        if (self) self->m_hwnd = hwnd;
    } else {
        self = reinterpret_cast<NativeCommandWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }
    if (!self) return DefWindowProcW(hwnd, msg, wParam, lParam);
    return self->handleMessage(hwnd, msg, wParam, lParam);
}

}  // namespace tools3000::ui
