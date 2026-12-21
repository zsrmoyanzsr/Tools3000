#pragma once
// TrayWindow — 旧 WebView 托盘菜单已拆除。右键走原生菜单。
// 保留任务栏/溢出区识别，以及测试用的显隐状态。

#ifndef TOOLS3000_UI_TRAYWINDOW_H
#define TOOLS3000_UI_TRAYWINDOW_H

#include <windows.h>
#include <atomic>
#include <cstdint>

namespace tools3000::ui {

class TrayWindow {
public:
    static constexpr UINT_PTR IDT_IDLE_DESTROY = 9002;
    static constexpr UINT_PTR IDT_DEFERRED_SUSPEND = 9003;
    static constexpr UINT_PTR IDT_REVEAL_FALLBACK = 9004;
    static constexpr UINT DEFERRED_SUSPEND_DELAY_MS = 30000;
    static constexpr UINT IDLE_DESTROY_TIMEOUT_MS = 600000;
    static constexpr UINT REVEAL_FALLBACK_WARM_MS = 320;
    static constexpr UINT REVEAL_FALLBACK_COLD_MS = 1400;

    static TrayWindow& instance();

    static constexpr bool shouldCloakOnShow(bool webReady, bool suspendedOrCold) noexcept {
        return !webReady || suspendedOrCold;
    }

    void preload(HINSTANCE hInstance);
    void show(HINSTANCE hInstance, int x, int y);
    void setContentSize(int width, int height);
    void markFrameReady(bool viaFallback = false);
    void hide();
    bool isVisible() const;
    void destroy();
    bool isWebViewReady() const { return m_webViewReady.load(); }
    bool canUseWebViewMenu() const noexcept { return false; }
    void setWebViewReady(bool ready) {
        m_webViewReady.store(ready);
        if (!ready) m_idleReleased.store(false);
    }
    bool isIdleReleased() const noexcept { return m_idleReleased.load(); }
    uint64_t getShowTimeTick() const { return m_showTimeTick; }
    uint64_t lastHideTimeTick() const { return m_lastHideTimeTick.load(); }
    POINT anchor() const { return m_anchor; }
    void releaseWebViewOnIdle() {}

    static inline bool isTaskbarOrOverflowWindow(HWND hwnd) {
        if (!hwnd || !IsWindow(hwnd)) return false;
        auto matchClass = [](HWND h) {
            wchar_t cls[128] = {};
            if (GetClassNameW(h, cls, static_cast<int>(sizeof(cls) / sizeof(cls[0]))) == 0) return false;
            if (_wcsicmp(cls, L"Shell_TrayWnd") == 0 ||
                _wcsicmp(cls, L"Shell_SecondaryTrayWnd") == 0 ||
                _wcsicmp(cls, L"NotifyIconOverflowWindow") == 0 ||
                _wcsicmp(cls, L"TopLevelWindowForOverflowXamlIsland") == 0 ||
                _wcsicmp(cls, L"XamlExplorerHostIslandWindow") == 0 ||
                _wcsicmp(cls, L"TrayNotifyWnd") == 0 ||
                _wcsicmp(cls, L"SysPager") == 0 ||
                _wcsicmp(cls, L"ToolbarWindow32") == 0) {
                return true;
            }
            if (_wcsicmp(cls, L"Windows.UI.Composition.DesktopWindowContentBridge") == 0) {
                HWND shell = GetShellWindow();
                if (shell) {
                    DWORD shellPid = 0, targetPid = 0;
                    GetWindowThreadProcessId(shell, &shellPid);
                    GetWindowThreadProcessId(h, &targetPid);
                    if (shellPid != 0 && targetPid == shellPid) return true;
                }
            }
            return false;
        };
        if (matchClass(hwnd)) return true;
        HWND root = GetAncestor(hwnd, GA_ROOT);
        if (root && root != hwnd && matchClass(root)) return true;
        return false;
    }

private:
    TrayWindow() = default;
    std::atomic<bool> m_visible{false};
    std::atomic<bool> m_webViewReady{false};
    std::atomic<bool> m_idleReleased{false};
    std::atomic<uint64_t> m_lastHideTimeTick{0};
    uint64_t m_showTimeTick{0};
    POINT m_anchor{};
};

}  // namespace tools3000::ui

#endif
