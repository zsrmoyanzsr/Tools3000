#pragma once
// NativeCommandWindow — Alt+Space / Win+V 的原生弹窗。
// 不创建 WebView2。外观按启动器来：图标、名称、Alt+数字，默认不展示路径。

#ifndef TOOLS3000_UI_NATIVECOMMANDWINDOW_H
#define TOOLS3000_UI_NATIVECOMMANDWINDOW_H

#include <windows.h>

#include <cstdint>
#include <cstddef>
#include <string>
#include <vector>

#include "search/LauncherBackend.h"

namespace tools3000::ui {

// UI-independent row-window state. Keeping this separate from HWND handling
// lets unit tests exercise every selection/scroll invariant without a live UI.
namespace launcher_viewport {

constexpr int kMaxVisibleRows = 8;

// Unmodified Home/End navigate the result list. Ctrl/Shift preserve the input
// caret/selection behavior (including Ctrl+Shift selection).
inline bool isListBoundaryKey(WPARAM key, bool ctrl, bool shift) noexcept {
    return (key == VK_HOME || key == VK_END) && !ctrl && !shift;
}

struct State {
    int rowCount = 0;
    int selected = 0;
    int firstVisible = 0;

    int visibleCount() const noexcept {
        return rowCount < kMaxVisibleRows ? rowCount : kMaxVisibleRows;
    }

    void reset(int count) noexcept {
        rowCount = count > 0 ? count : 0;
        selected = 0;
        firstVisible = 0;
    }

    void select(int index) noexcept {
        if (rowCount == 0) {
            selected = 0;
            firstVisible = 0;
            return;
        }
        selected = index < 0 ? 0 : (index >= rowCount ? rowCount - 1 : index);
        const int lastVisible = firstVisible + visibleCount() - 1;
        if (selected < firstVisible) firstVisible = selected;
        if (selected > lastVisible) firstVisible = selected - visibleCount() + 1;
    }

    void move(int delta) noexcept {
        select(selected + delta);
    }

    void page(int direction) noexcept {
        if (visibleCount() == 0) return;
        const int maxOffset = rowCount - visibleCount();
        if (direction < 0) {
            firstVisible = firstVisible > visibleCount() ? firstVisible - visibleCount() : 0;
        } else {
            firstVisible = firstVisible + visibleCount() < maxOffset
                ? firstVisible + visibleCount() : maxOffset;
        }
        move(direction * visibleCount());
    }

    void edge(bool last) noexcept {
        select(last ? rowCount - 1 : 0);
    }

    void scroll(int delta) noexcept {
        if (rowCount == 0) return;
        const int maxOffset = rowCount - visibleCount();
        firstVisible += delta;
        if (firstVisible < 0) firstVisible = 0;
        if (firstVisible > maxOffset) firstVisible = maxOffset;
        const int lastVisible = firstVisible + visibleCount() - 1;
        if (selected < firstVisible) select(firstVisible);
        else if (selected > lastVisible) select(lastVisible);
    }
};

}  // namespace launcher_viewport

class NativeCommandWindow {
public:
    static NativeCommandWindow& instance();

    void toggleSearch();
    void toggleClipboard();
    void hide();
    bool isVisible() const;

private:
    struct CommandRow {
        std::string id;
        std::wstring title;
        std::wstring subtitle;
        std::wstring iconPath;
        std::string path;
        std::string action;
        std::string ruleId;
        std::string resultType;
        uint64_t clipId = 0;
    };

    NativeCommandWindow() = default;
    void show(bool clipboard);
    void refresh();
    void moveSelection(int delta);
    void scrollSelection(int delta);
    bool handleSelectionKey(WPARAM key);
    void setSelection(int index);
    void activateSelection();
    void activateIndex(int index);
    void openLegacySearch();
    void resizeToContent();
    void ensureFonts();
    void paint(HDC dc, const RECT& client);
    int dpi() const;
    int queryHeight() const;
    int rowHeight() const;
    int rowAtPoint(int y) const;
    void armHoverGate();
    bool hoverMovedEnough();
    LRESULT handleMessage(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);

    static LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);
    static LRESULT CALLBACK viewProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);

    // 自研单行输入：不再使用原生 EDIT 控件（它是闪烁的物理根源）。
    // 文本/选区/光标/横滚全部是自己的状态机，像素只由 viewProc 画一遍。
    void invalidateView();
    void commitInputText(std::wstring text, size_t caretPos);
    void insertInputText(const std::wstring& text);
    bool hasInputSelection() const;
    bool deleteInputSelection();
    void moveInputCaret(size_t pos, bool extend);
    size_t inputIndexFromPoint(int x);
    void ensureInputCaretVisible();
    void placeInputImeWindow();
    void selectInputWordAt(size_t index);

    HWND m_hwnd = nullptr;
    HWND m_view = nullptr;  // 输入与绘制的唯一窗口
    HFONT m_font = nullptr;
    HFONT m_badgeFont = nullptr;
    HBRUSH m_brush = nullptr;
    HWND m_pasteTarget = nullptr;
    std::wstring m_inputText;
    std::wstring m_composition;
    size_t m_caret = 0;    // 插入点（选区活动端）
    size_t m_anchor = 0;   // 选区锚点端
    int m_scrollDx = 0;    // 横向滚动（像素，<= 0）
    bool m_caretBlinkOn = true;
    bool m_dragSelecting = false;
    std::vector<std::pair<std::wstring, size_t>> m_undo;
    std::vector<CommandRow> m_rows;
    tools3000::search::LauncherBackend m_launcher;
    launcher_viewport::State m_viewport;
    POINT m_hoverGateOrigin{};
    bool m_hoverArmed = false;
    int m_fontDpi = 0;
    int m_fileRetryLeft = 0;
    uint64_t m_shownAt = 0;
    uint64_t m_animStart = 0;
    int m_animTargetY = 0;
    bool m_animating = false;
    bool m_tookForeground = false;
    int m_foregroundTries = 0;
    bool m_placingIme = false;
    bool m_clipboard = false;
    bool m_updating = false;
    bool m_classRegistered = false;
};

}  // namespace tools3000::ui

#endif
