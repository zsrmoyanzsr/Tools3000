#pragma once
// ClipboardWindow — 原生 Win32 剪贴板历史面板。不创建 WebView2。
// Win+V：深色卡片列表、自绘搜索、图片缩略图、类型与时间，单击或回车粘贴。

#ifndef TOOLS3000_UI_CLIPBOARDWINDOW_H
#define TOOLS3000_UI_CLIPBOARDWINDOW_H

#include <windows.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>
#include "core/utils/DpiUtils.h"

namespace tools3000::ui {

class ClipboardWindow final {
public:
    static ClipboardWindow& instance();

    void toggle(HINSTANCE hInstance = nullptr);
    void show(HINSTANCE hInstance = nullptr);
    void hide();
    void destroy();

    bool isVisible() const noexcept;
    bool isForegroundActive() const noexcept;
    bool isFocusActivated() const noexcept { return m_focusActivated.load(std::memory_order_acquire); }
    void setActiveSelectedImageId(uint64_t id) noexcept { m_activeSelectedImageId.store(id, std::memory_order_release); }
    uint64_t activeSelectedImageId() const noexcept { return m_activeSelectedImageId.load(std::memory_order_acquire); }
    bool isPinned() const noexcept { return m_pinned; }
    bool isMaximized() const noexcept { return m_maximized; }
    void setPinned(bool pinned);
    void toggleMaximize();
    void requestInteractiveFocus();
    HWND getHwnd() const noexcept { return m_hwnd; }
    HWND previousForegroundHwnd() const noexcept { return m_previousForegroundHwnd; }
    HWND resolvePasteTargetHwnd() const noexcept;

    struct MonitorLayoutTarget {
        std::string deviceName;
        RECT workArea{};
        unsigned dpi = 96;
        bool isPrimary = false;
    };

    struct PlacementInput {
        std::string mode = "follow_mouse";
        int widthDip = 440;
        int heightDip = 560;
        bool hasAnchor = false;
        int anchorX = 0;
        int anchorY = 0;
        double anchorRelX = 0.5;
        double anchorRelY = 0.38;
        std::string anchorMonitorDevice;
    };

    struct ResolvedPlacement {
        RECT rect{};
        unsigned targetDpi = 96;
        std::string targetMonitorDevice;
        bool usedFallbackMonitor = false;
    };

    static inline ResolvedPlacement resolveTargetPlacement(
        const PlacementInput& input,
        const std::vector<MonitorLayoutTarget>& monitors,
        const std::string& activeMonitorDevice) noexcept {
        ResolvedPlacement out{};
        if (monitors.empty()) {
            out.rect = RECT{100, 100, 100 + std::clamp(input.widthDip, 360, 480),
                            100 + std::clamp(input.heightDip, 420, 1600)};
            out.targetDpi = 96;
            return out;
        }

        auto findByDevice = [&](const std::string& dev) -> const MonitorLayoutTarget* {
            if (dev.empty()) return nullptr;
            for (const auto& m : monitors) {
                if (_stricmp(m.deviceName.c_str(), dev.c_str()) == 0) return &m;
            }
            return nullptr;
        };
        auto findPrimary = [&]() -> const MonitorLayoutTarget* {
            for (const auto& m : monitors) {
                if (m.isPrimary) return &m;
            }
            return &monitors.front();
        };

        const MonitorLayoutTarget* activeMon = findByDevice(activeMonitorDevice);
        if (!activeMon) activeMon = findPrimary();

        const bool useSavedAnchor =
            (input.mode == "fixed" || input.mode == "remember_last") && input.hasAnchor;

        const MonitorLayoutTarget* targetMon = activeMon;
        bool exactMonitorFound = false;
        if (useSavedAnchor) {
            if (const auto* byDev = findByDevice(input.anchorMonitorDevice)) {
                targetMon = byDev;
                exactMonitorFound = true;
            } else {
                for (const auto& m : monitors) {
                    if (input.anchorX >= m.workArea.left && input.anchorX < m.workArea.right &&
                        input.anchorY >= m.workArea.top && input.anchorY < m.workArea.bottom) {
                        targetMon = &m;
                        exactMonitorFound = true;
                        break;
                    }
                }
                if (!exactMonitorFound) {
                    targetMon = findPrimary();
                    out.usedFallbackMonitor = true;
                }
            }
        }

        const RECT work = targetMon->workArea;
        const unsigned dpi = (targetMon->dpi >= 72) ? targetMon->dpi : 96u;
        const float scale = tools3000::core::dpi::scaleForDpi(dpi);
        const int minW = tools3000::core::dpi::scaleMetric(360, scale);
        const int minH = tools3000::core::dpi::scaleMetric(420, scale);
        const int maxW = tools3000::core::dpi::scaleMetric(480, scale);
        const int workW = (std::max)(minW, static_cast<int>(work.right - work.left));
        const int workH = (std::max)(minH, static_cast<int>(work.bottom - work.top));

        const int desiredDipW = std::clamp(input.widthDip, 360, 480);
        const int desiredDipH = std::clamp(input.heightDip, 420, 1600);
        int targetW = std::clamp(tools3000::core::dpi::scaleMetric(desiredDipW, scale), minW, (std::min)(maxW, workW));
        int targetH = std::clamp(tools3000::core::dpi::scaleMetric(desiredDipH, scale), minH, workH);

        int x = 0;
        int y = 0;
        if (!useSavedAnchor) {
            const int maxCenterW = (std::max)(minW, workW - 32);
            const int maxCenterH = (std::max)(minH, workH - 32);
            targetW = (std::min)(targetW, maxCenterW);
            targetH = (std::min)(targetH, maxCenterH);
            x = work.left + (workW - targetW) / 2;
            y = work.top + static_cast<int>((workH - targetH) * 0.38);
        } else if (exactMonitorFound) {
            x = std::clamp(input.anchorX, static_cast<int>(work.left), static_cast<int>(work.right - targetW));
            y = std::clamp(input.anchorY, static_cast<int>(work.top), static_cast<int>(work.bottom - targetH));
        } else {
            const double relX = std::clamp(input.anchorRelX, 0.0, 1.0);
            const double relY = std::clamp(input.anchorRelY, 0.0, 1.0);
            x = work.left + static_cast<int>(std::lround((workW - targetW) * relX));
            y = work.top + static_cast<int>(std::lround((workH - targetH) * relY));
            x = std::clamp(x, static_cast<int>(work.left), static_cast<int>(work.right - targetW));
            y = std::clamp(y, static_cast<int>(work.top), static_cast<int>(work.bottom - targetH));
        }

        out.rect = RECT{x, y, x + targetW, y + targetH};
        out.targetDpi = dpi;
        out.targetMonitorDevice = targetMon->deviceName;
        return out;
    }

    bool captureCurrentBoundsAsFixed();
    bool toggleFixedPlacement();
    void resetPlacementToDefault();
    void applyPlacementSettingsNow();

    static HWND resolveValidTargetForegroundHwnd(HWND candidate, HWND selfHwnd) noexcept;

    static constexpr bool shouldHideOnToggle(
        bool visible,
        bool pendingReveal,
        bool foregroundActive,
        bool focusPreserving = false) noexcept {
        return visible && !pendingReveal && (focusPreserving || foregroundActive);
    }

    void armPasteKeepOpenGrace() noexcept;
    void markPasteKeepOpenSession();

    static bool shouldAutoHideOnDeactivate(
        bool visible,
        bool pendingReveal,
        bool pinned,
        bool inSizeMove,
        bool inNativeDrag,
        uint64_t nowTick,
        uint64_t showTick,
        uint64_t lastNativeDragEndTick,
        bool dragSessionHold = false,
        bool hideOnBlurEnabled = true,
        uint64_t lastPasteKeepOpenTick = 0) noexcept {
        if (!hideOnBlurEnabled || !visible || pendingReveal || pinned || inSizeMove || inNativeDrag || dragSessionHold) {
            return false;
        }
        if (nowTick >= showTick && (nowTick - showTick) <= 200) {
            return false;
        }
        if (lastNativeDragEndTick != 0 &&
            nowTick >= lastNativeDragEndTick &&
            (nowTick - lastNativeDragEndTick) < NATIVE_DRAG_HIDE_GRACE_MS) {
            return false;
        }
        if (lastPasteKeepOpenTick != 0 &&
            nowTick >= lastPasteKeepOpenTick &&
            (nowTick - lastPasteKeepOpenTick) < PASTE_KEEP_OPEN_GRACE_MS) {
            return false;
        }
        return true;
    }

    static constexpr UINT DEFERRED_SUSPEND_DELAY_MS = 25000;
    static constexpr UINT IDLE_DESTROY_TIMEOUT_MS = 600000;
    static constexpr UINT REVEAL_FALLBACK_WARM_MS = 380;
    static constexpr UINT REVEAL_FALLBACK_COLD_MS = 1400;

    static constexpr bool shouldCloakOnShow(bool webReady, bool suspendedOrCold) noexcept {
        return !webReady || suspendedOrCold;
    }

    void pushEventJson(const std::string& envelopeJson);
    void applyThemeChrome();

private:
    struct ClipRow {
        uint64_t id = 0;
        std::wstring title;
        std::wstring preview;
        std::wstring meta;
        std::string kind;
        std::string sourceApp;
        std::string colorHex;
        int imageWidth = 0;
        int imageHeight = 0;
        uint64_t createdAt = 0;
        bool pinned = false;
        bool junkHidden = false;
        bool hasThumb = false;
    };

    struct ListEntry {
        bool header = false;
        std::wstring headerText;
        int rowIndex = -1;
    };

    ClipboardWindow() = default;
    ~ClipboardWindow();
    ClipboardWindow(const ClipboardWindow&) = delete;
    ClipboardWindow& operator=(const ClipboardWindow&) = delete;

    bool createWindow(HINSTANCE hInstance);
    void updatePlacement();
    void reloadItems();
    void rebuildList();
    void paint(HDC dc, const RECT& client);
    void paintPreview(HDC dc, const RECT& client);
    void pasteIndex(int index, bool plainText = false, bool autoPaste = true);
    void copyIndex(int index);
    void pinIndex(int index);
    void openIndexLocation(int index);
    void showRowMenu(int index, POINT screenPt);
    void deleteIndex(int index);
    void setHoverIndex(int index);
    void setSelectedIndex(int index);
    void armHoverGate();
    bool hoverMovedEnough();
    void ensureFonts();
    int dpi() const;
    int headerHeight() const;
    int rowHeight() const;
    int groupHeight() const;
    int previewHeight() const;
    int footerHeight() const;
    int listTop() const;
    int listBottom(const RECT& client) const;
    int rowAtPoint(int y) const;
    int chipAtPoint(int x, int y) const;
    bool preferChinese() const;
    std::wstring currentQuery() const;
    void installForegroundTracker();
    void uninstallForegroundTracker();
    void layoutSearch();
    void insertQueryText(const std::wstring& text);
    void placeImeWindow();
    HBITMAP loadThumb(uint64_t id, int maxEdge);
    void pruneThumbs();
    void clearThumbs();
    RECT searchRect() const;
    RECT chipRect(int index) const;
    void ensurePreviewWindow();
    void updatePreviewPopup();
    void hidePreviewPopup();
    int previewTargetIndex() const;
    int rowClientY(int rowIndex) const;

    static LRESULT CALLBACK windowProc(HWND hwnd, UINT uMsg, WPARAM wParam, LPARAM lParam);
    static LRESULT CALLBACK previewProc(HWND hwnd, UINT uMsg, WPARAM wParam, LPARAM lParam);
    static void CALLBACK foregroundWinEventProc(
        HWINEVENTHOOK hWinEventHook,
        DWORD event,
        HWND hwnd,
        LONG idObject,
        LONG idChild,
        DWORD idEventThread,
        DWORD dwmsEventTime);

    static constexpr UINT_PTR IDT_IDLE_DESTROY = 2102;
    static constexpr UINT_PTR IDT_DEFERRED_SUSPEND = 2103;
    static constexpr UINT_PTR IDT_REVEAL_FALLBACK = 2104;
    static constexpr UINT_PTR IDT_PASTE_TOPMOST_RELEASE = 2105;
    static constexpr UINT_PTR IDT_CARET_BLINK = 2106;
    static constexpr uint64_t NATIVE_DRAG_HIDE_GRACE_MS = 1200;
    static constexpr uint64_t PASTE_KEEP_OPEN_GRACE_MS = 1200;
    static constexpr UINT WM_CLIPBOARD_VERIFY_DEACTIVATED = WM_APP + 29;
    static constexpr UINT WM_CLIPBOARD_CAPTURE_FOREGROUND = WM_APP + 30;

    HWND m_hwnd = nullptr;
    HWND m_preview = nullptr;
    HWND m_previousForegroundHwnd = nullptr;
    HWINEVENTHOOK m_fgEventHook = nullptr;
    HFONT m_font = nullptr;
    HFONT m_smallFont = nullptr;
    HFONT m_titleFont = nullptr;
    HFONT m_badgeFont = nullptr;
    int m_fontDpi = 0;

    std::atomic<bool> m_visible{false};
    std::atomic<bool> m_focusActivated{false};
    std::atomic<uint64_t> m_activeSelectedImageId{0};
    std::atomic<uint64_t> m_generation{0};
    std::atomic<bool> m_inNativeDrag{false};
    size_t m_outsideClickSubId = 0;
    std::unordered_set<DWORD> m_consumedNavVks;
    std::mutex m_navMutex;

    bool m_pendingReveal = false;
    bool m_pinned = false;
    bool m_dragSessionHold = false;
    bool m_maximized = false;
    bool m_inSizeMove = false;
    bool m_draggingWindowMove = false;
    bool m_applyingProgrammaticPlacement = false;
    bool m_hasCustomBounds = false;
    RECT m_customBounds{};
    uint64_t m_showTimeTick = 0;
    uint64_t m_lastNativeDragEndTick = 0;
    std::atomic<uint64_t> m_lastPasteKeepOpenTick{0};
    bool m_pasteTopmostHold = false;
    std::vector<ClipRow> m_rows;
    std::vector<ListEntry> m_list;
    std::unordered_map<uint64_t, HBITMAP> m_thumbs;
    int m_selected = 0;
    int m_hover = -1;
    POINT m_hoverGateOrigin{};
    bool m_hoverArmed = false;
    int m_scroll = 0;
    int m_kindFilter = 0;
    std::wstring m_query;
    std::wstring m_composition;
    size_t m_caret = 0;
    bool m_caretOn = true;
    bool m_placingIme = false;
};

}  // namespace tools3000::ui

#endif  // TOOLS3000_UI_CLIPBOARDWINDOW_H
