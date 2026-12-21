#pragma once
// QuickLookWindow — 旧 WebView 空格预览已拆除。入口保持关闭。

#include <windows.h>
#include <atomic>
#include <string>

namespace tools3000::ui {

class QuickLookWindow {
public:
    static QuickLookWindow& instance();

    void show(const std::wstring& filePath, HINSTANCE hInstance = nullptr);
    void previewFile(const std::wstring& filePath);
    void notifyFrontendReady();
    void requestFallbackMediaAsync(const std::wstring& filePath, const std::string& mediaKind);
    void stepSiblingAsync(int delta);
    void fitWindowForContent(const std::string& fileType, int contentPixelW, int contentPixelH, bool isFallbackCard = false);
    bool toggleMaximize();
    bool togglePin();
    void setOfficeNativeViewMode(bool enabled);
    void updateNativePreviewViewport(int clientLeft, int clientTop, int clientRight, int clientBottom);
    void hide();
    bool isVisible() const;
    bool isForegroundActive() const noexcept;
    void destroy();

    std::wstring currentFilePath() const { return {}; }
    HWND getHwnd() const { return nullptr; }
    bool isWebViewReady() const noexcept { return false; }
    bool isPdfPreviewActive() const noexcept { return false; }
    bool isPinned() const noexcept { return false; }

private:
    QuickLookWindow() = default;
};

}  // namespace tools3000::ui
