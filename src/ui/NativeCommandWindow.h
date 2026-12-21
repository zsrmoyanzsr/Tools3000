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
    int m_selected = 0;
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
