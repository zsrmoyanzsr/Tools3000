#pragma once
// SettingsWindow — 原生 Win32 设置窗口。不创建 WebView2。
// 覆盖常规、剪贴板、搜索启动器和截图热键。

#ifndef TOOLS3000_UI_SETTINGSWINDOW_H
#define TOOLS3000_UI_SETTINGSWINDOW_H

#include <windows.h>
#include <string>
#include <vector>

namespace tools3000::ui {

struct SettingsWindowConfig {
    int width  = 860;
    int height = 640;
    int posX = 0;
    int posY = 0;
    bool hasCustomPlacement = false;
    bool startCentered = true;
    bool devToolsEnabled = false;
    std::string devServerUrl;
};

class SettingsWindow {
public:
    static SettingsWindow& instance();

    HWND hwnd() const { return m_hwnd; }

    void restoreFocusToWebView();

    void show(HINSTANCE hInstance);
    void preload(HINSTANCE hInstance);
    void hide();
    bool isVisible() const;
    void destroy();

    void setConfig(const SettingsWindowConfig& config) { m_config = config; }

    void navigateTo(const std::string& path);
    void pushEventToFrontend(const std::string& eventName, const std::string& dataJson);

    void minimize();
    void toggleMaximize();
    void close();
    void dragMove();
    void showSystemMenu(int screenX = -1, int screenY = -1);
    void startResize(const std::string& edge);
    bool isMaximized() const;

private:
    SettingsWindow() = default;
    SettingsWindow(const SettingsWindow&) = delete;
    SettingsWindow& operator=(const SettingsWindow&) = delete;

    bool createWindow(HINSTANCE hInstance);
    void createControls();
    void layoutControls();
    void loadFromConfig();
    void applyLanguage();
    void applyAutoStart(bool enabled);
    void applyHideTray(bool hidden);
    void applyTrayLeftClick();
    void applyLogLevel();
    void applyClipboardFromControls();
    void applySearchFromControls();
    void applyCaptureFromControls();
    void applyHotkey(const char* name, HWND edit);
    void quitApp();
    void refreshLabels();
    void showTab(int tab);
    void invalidateNavButtons();
    void applyPersistedPlacementIfAny();
    void persistGeometry();
    bool preferChinese() const;
    int dpi() const;
    void paintChrome(HDC dc, const RECT& client);

    static LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);

    HWND m_hwnd = nullptr;
    HINSTANCE m_hInstance = nullptr;
    SettingsWindowConfig m_config;
    HFONT m_font = nullptr;
    HFONT m_titleFont = nullptr;
    HBRUSH m_bgBrush = nullptr;
    HBRUSH m_editBrush = nullptr;
    bool m_visible = false;
    bool m_loading = false;
    int m_fontDpi = 0;
    int m_tab = 0;
    int m_labelsChinese = -1;

    HWND m_title = nullptr;
    HWND m_navGeneral = nullptr;
    HWND m_navClipboard = nullptr;
    HWND m_navSearch = nullptr;
    HWND m_navCapture = nullptr;

    HWND m_langLabel = nullptr;
    HWND m_langCombo = nullptr;
    HWND m_autoStart = nullptr;
    HWND m_hideTray = nullptr;
    HWND m_trayLeftLabel = nullptr;
    HWND m_trayLeftCombo = nullptr;
    HWND m_logLabel = nullptr;
    HWND m_logCombo = nullptr;
    HWND m_quit = nullptr;
    HWND m_hint = nullptr;

    HWND m_clipEnabled = nullptr;
    HWND m_clipImages = nullptr;
    HWND m_clipFiles = nullptr;
    HWND m_clipAutoPaste = nullptr;
    HWND m_clipSingleClick = nullptr;
    HWND m_clipHidePaste = nullptr;
    HWND m_clipHideBlur = nullptr;
    HWND m_clipMaxItemsLabel = nullptr;
    HWND m_clipMaxItems = nullptr;
    HWND m_clipMaxDaysLabel = nullptr;
    HWND m_clipMaxDays = nullptr;
    HWND m_clipHotkeyLabel = nullptr;
    HWND m_clipHotkey = nullptr;

    HWND m_searchCategoryLabel = nullptr;
    HWND m_searchCategory = nullptr;
    HWND m_searchHotkeyLabel = nullptr;
    HWND m_searchHotkey = nullptr;
    HWND m_searchPinyin = nullptr;
    HWND m_searchHideBlur = nullptr;
    HWND m_searchHint = nullptr;

    HWND m_shotHotkeyLabel = nullptr;
    HWND m_shotHotkey = nullptr;
    HWND m_shotCopy = nullptr;
    HWND m_shotSave = nullptr;
    HWND m_shotCursor = nullptr;
    HWND m_shotDetect = nullptr;
    HWND m_shotHint = nullptr;

    HWND m_missing = nullptr;
    std::vector<HWND> m_generalCtrls;
    std::vector<HWND> m_clipboardCtrls;
    std::vector<HWND> m_searchCtrls;
    std::vector<HWND> m_captureCtrls;
};

}  // namespace tools3000::ui

#endif  // TOOLS3000_UI_SETTINGSWINDOW_H
