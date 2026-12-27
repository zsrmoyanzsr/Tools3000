#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>

#include "core/utils/Export.h"

#include <functional>

namespace tools3000::core::gpui {

// ─────────────────────────────────────────────────────────────────────────────
// TaskbarSearchBox — Qiankun 任务栏搜索 pill
//
// 自包含 Win32 分层窗口（WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST |
// WS_EX_LAYERED），不抢焦点、不进入 Alt+Tab。绘制采用 GDI+ 预乘 alpha 位图 +
// UpdateLayeredWindow，支持圆角、放大镜图标、占位文案、hover/press 动效、
// 深浅色任务栏适配与 DPI 缩放。
//
// 定位优先贴近主屏 Shell_TrayWnd：
//   - Win11 居中任务栏：优先放到居中图标区左侧空闲区；
//   - Win10 / 经典任务栏：优先任务列表左侧；空间不足时回退到任务栏右侧空闲区，
//     始终避开系统托盘；
//   - 支持任务栏位于上/下/左/右；自动隐藏、无任务栏、副屏任务栏时安全隐藏；
//   - 监听 TaskbarCreated / WM_DISPLAYCHANGE / WM_DPICHANGED / WM_SETTINGCHANGE，
//     并以低频 timer 兜底重新定位。
//
// 纯几何/定位辅助函数独立导出，便于单测。
// ─────────────────────────────────────────────────────────────────────────────

struct TaskbarBoxRect {
    int left = 0;
    int top = 0;
    int right = 0;
    int bottom = 0;

    int width() const noexcept { return right - left; }
    int height() const noexcept { return bottom - top; }
    bool empty() const noexcept { return right <= left || bottom <= top; }

    bool intersects(const TaskbarBoxRect& other) const noexcept {
        return left < other.right && right > other.left &&
               top < other.bottom && bottom > other.top;
    }
};

enum class TaskbarBoxEdge {
    Top,
    Bottom,
    Left,
    Right,
};

struct TaskbarBoxLayoutInput {
    TaskbarBoxRect taskbar;
    TaskbarBoxRect monitor;
    TaskbarBoxRect workArea;
    TaskbarBoxRect startButton;
    TaskbarBoxRect taskList;
    TaskbarBoxRect tray;
    bool centered = false;
    bool taskbarAutoHide = false;
    bool hasTaskbar = true;
    bool primaryMonitor = true;
    int dpi = 96;
    int preferredWidthDip = 204;
    int pillHeightDip = 32;
    int marginDip = 6;
    int gapDip = 8;
    int shadowPadDip = 4;
};

struct TaskbarBoxPlacement {
    TaskbarBoxRect windowRect;
    TaskbarBoxRect pillRect;
    bool visible = false;
    bool compact = false;
};

TOOLS3000CORE_API TaskbarBoxEdge detectTaskbarBoxEdge(
    const TaskbarBoxRect& taskbar, const TaskbarBoxRect& monitor) noexcept;

TOOLS3000CORE_API TaskbarBoxPlacement computeTaskbarBoxPlacement(
    const TaskbarBoxLayoutInput& input) noexcept;

class TOOLS3000CORE_API TaskbarSearchBox final {
public:
    using ActivateCallback = std::function<void()>;

    static TaskbarSearchBox& instance();

    TaskbarSearchBox(const TaskbarSearchBox&) = delete;
    TaskbarSearchBox& operator=(const TaskbarSearchBox&) = delete;

    // Creates the layered window and attaches it to the primary taskbar.
    // Returns false on creation failure; callers should log and continue.
    bool start(HWND owner, ActivateCallback onActivate = {});
    void stop();

    bool isVisible() const noexcept;

    // Can be called before start(); disabled boxes stay hidden.
    void setEnabled(bool enabled);
    bool isEnabled() const noexcept;

    void reposition();

private:
    TaskbarSearchBox();
    ~TaskbarSearchBox();

    static bool ensureWindowClass();
    static LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);

    void handleTimer(UINT_PTR timerId);
    void handleMouseMove();
    void handleMouseLeave();
    void handleLeftButtonDown();
    void handleLeftButtonUp();
    void triggerActivate();
    void reloadSystemSettings();
    void startAnimation();
    void stopAnimation();
    void updateAnimation();
    void hideWindow();
    bool renderAndPresent();
    bool present();
    bool ensureSurface(int width, int height);
    void releaseSurface();
    void drawIntoSurface();
    bool readLightTheme() const;
    bool readCenteredTaskbar(bool& available) const;

    HWND m_hwnd = nullptr;
    HWND m_owner = nullptr;
    UINT m_taskbarCreatedMsg = 0;
    ActivateCallback m_onActivate;

    bool m_enabled = true;
    bool m_showing = false;
    bool m_hovered = false;
    bool m_pressed = false;
    bool m_trackingMouse = false;
    bool m_animating = false;
    bool m_lightTheme = false;
    bool m_centeredTaskbar = false;
    bool m_centeredTaskbarAvailable = false;
    bool m_compact = false;
    uint32_t m_repositionTickCount = 0;

    float m_hoverT = 0.0f;
    float m_pressT = 0.0f;
    int m_pillWidth = 0;
    int m_pillHeight = 0;
    int m_winWidth = 0;
    int m_winHeight = 0;
    int m_shadowPad = 0;
    int m_dpi = 96;
    TaskbarBoxRect m_windowRect{};

    HDC m_memDC = nullptr;
    HBITMAP m_dib = nullptr;
    HGDIOBJ m_oldBitmap = nullptr;
    void* m_bits = nullptr;
    int m_surfaceW = 0;
    int m_surfaceH = 0;
};

}  // namespace tools3000::core::gpui
