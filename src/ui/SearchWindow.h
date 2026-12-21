#pragma once
// SearchWindow — 旧 WebView 搜索窗已拆除。show() 改开原生启动器。
// 保留测试仍在用的静态策略函数。

#include "core/utils/DpiUtils.h"

#include <windows.h>
#include <atomic>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>

namespace tools3000::ui {

class SearchWindow {
public:
    static SearchWindow& instance();

    void preload(HINSTANCE hInstance);
    void show(HINSTANCE hInstance);
    void hide();
    void minimize();
    bool isVisible() const;
    bool isMinimized() const;
    bool isForegroundActive() const;
    void destroy();
    void setWindowSize(int baseWidth, int baseHeight, bool forceCenter = false);
    std::pair<int, int> getWindowSize() const;
    void setMaximized(bool maximized);
    void toggleMaximized();
    bool isMaximized() const { return m_isMaximized.load(); }
    void setPinned(bool pinned);
    bool isPinned() const { return m_isPinned.load(); }
    void dragMove();
    void showSystemMenu(int screenX = -1, int screenY = -1);
    HWND getHwnd() const { return m_hwnd; }
    void focusSearchIfVisible();
    void applyFolderScope(const std::string& folderPath);
    void markFirstPaintReady(bool viaFallback = false);
    void triggerQuickLookForSelection(bool fallbackMinimizeIfEmpty = false);
    void syncQuickLookForSelection();
    void stepQuickLookSelection(int delta);
    void setMenuActive(bool active) {
        m_menuActive.store(active);
        if (!active) m_lastMenuCloseTick.store(GetTickCount64());
    }
    bool isMenuActive() const {
        if (m_menuActive.load()) return true;
        const uint64_t now = GetTickCount64();
        const uint64_t closeTick = m_lastMenuCloseTick.load();
        return closeTick > 0 && now >= closeTick && (now - closeTick) < 600;
    }

    static constexpr DWORD NativeWindowExStyle = WS_EX_APPWINDOW;
    static constexpr DWORD NativeWindowStyle = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;

    enum class ToggleAction { ShowOrFocus, Minimize };

    static constexpr ToggleAction resolveToggleAction(
        bool visible, bool minimized, bool foreground) noexcept {
        return (visible && !minimized && foreground)
            ? ToggleAction::Minimize
            : ToggleAction::ShowOrFocus;
    }

    struct BlurHideContext {
        bool hideOnBlurEnabled = false;
        bool visible = false;
        bool minimized = false;
        bool foregroundActive = false;
        bool pinned = false;
        bool menuOrDragActive = false;
        bool quickLookVisible = false;
        bool foregroundOwnedBySearchOrMenu = false;
        uint64_t elapsedSinceShowMs = 0;
    };

    static constexpr uint64_t BlurHideShowGraceMs = 250;

    static constexpr bool shouldAutoHideOnBlur(const BlurHideContext& ctx) noexcept {
        if (!ctx.hideOnBlurEnabled) return false;
        if (!ctx.visible || ctx.minimized || ctx.foregroundActive) return false;
        if (ctx.pinned || ctx.menuOrDragActive || ctx.quickLookVisible) return false;
        if (ctx.foregroundOwnedBySearchOrMenu) return false;
        if (ctx.elapsedSinceShowMs < BlurHideShowGraceMs) return false;
        return true;
    }

    static constexpr bool shouldWarmUpSearchServiceOnShow(std::string_view defaultCategory) noexcept {
        return defaultCategory != "app" && defaultCategory != "bookmark";
    }

    static constexpr bool shouldDeferServiceWarmupOnShow(
        bool webViewReady, bool wasSuspended, bool wasMinimized) noexcept {
        return !webViewReady || wasSuspended || wasMinimized;
    }

    static constexpr bool shouldCloakOnShow(
        bool webViewReady, bool uiFirstPaintReady, bool wasSuspended, bool wasMinimized) noexcept {
        return webViewReady && (!uiFirstPaintReady || wasSuspended || wasMinimized);
    }

    static constexpr bool shouldStartBackgroundFirstPaintWarmup(
        bool visible, bool webViewReady, bool uiFirstPaintReady, bool alreadyWarming) noexcept {
        return !visible && webViewReady && !uiFirstPaintReady && !alreadyWarming;
    }

    static constexpr bool shouldTriggerCompositorSwapKick(
        bool explicitForceKick, bool wasSuspended) noexcept {
        return explicitForceKick || wasSuspended;
    }

    static constexpr bool shouldDeferCompositorKickUntilUncloaked(
        bool isCloaked, bool needKick) noexcept {
        return isCloaked && needKick;
    }

    static constexpr bool shouldTriggerPostUncloakRecoveryKick(
        bool wasCloaked, bool viaFallback) noexcept {
        return wasCloaked && viaFallback;
    }

    static constexpr UINT FirstPaintUncloakTimeoutMs = 1500;
    static constexpr UINT SuspendedWarmupFallbackDelayMs = 320;
    static constexpr uint64_t LoadingManualRetryGraceMs = 8000;
    static constexpr uint64_t AutoRebuildWindowMs = 30000;
    static constexpr uint32_t MaxAutoRebuildsPerWindow = 2;

    enum class WebViewStatus : uint8_t {
        Loading = 0,
        Ready = 1,
        MissingRuntime = 2,
        InitFailed = 3,
        RenderCrashed = 4,
    };

    static constexpr bool shouldAllowManualRetryInStatus(
        WebViewStatus status, bool webViewInitializing, uint64_t elapsedInitMs) noexcept {
        if (status == WebViewStatus::InitFailed || status == WebViewStatus::RenderCrashed) {
            return !webViewInitializing;
        }
        if (status == WebViewStatus::Loading) {
            return !webViewInitializing || elapsedInitMs >= LoadingManualRetryGraceMs;
        }
        return false;
    }

    static LRESULT calculateHitTest(const RECT& rc, POINT pt, float scale) {
        const int corner = tools3000::core::dpi::scaleMetric(8, scale);
        const int border = tools3000::core::dpi::scaleMetric(6, scale);
        if (pt.y < rc.top + corner && pt.x < rc.left + corner) return HTTOPLEFT;
        if (pt.y < rc.top + corner && pt.x >= rc.right - corner) return HTTOPRIGHT;
        if (pt.y >= rc.bottom - corner && pt.x < rc.left + corner) return HTBOTTOMLEFT;
        if (pt.y >= rc.bottom - corner && pt.x >= rc.right - corner) return HTBOTTOMRIGHT;
        if (pt.y < rc.top + border) return HTTOP;
        if (pt.y >= rc.bottom - border) return HTBOTTOM;
        if (pt.x < rc.left + border) return HTLEFT;
        if (pt.x >= rc.right - border) return HTRIGHT;
        return HTCLIENT;
    }

private:
    SearchWindow() = default;
    HWND m_hwnd = nullptr;
    std::atomic<bool> m_isPinned{false};
    std::atomic<bool> m_isMaximized{false};
    std::atomic<bool> m_menuActive{false};
    std::atomic<uint64_t> m_lastMenuCloseTick{0};
};

}  // namespace tools3000::ui
