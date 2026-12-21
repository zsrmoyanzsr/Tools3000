#include "ui/QuickLookWindow.h"

namespace tools3000::ui {

QuickLookWindow& QuickLookWindow::instance() {
    static QuickLookWindow inst;
    return inst;
}

void QuickLookWindow::show(const std::wstring&, HINSTANCE) {}
void QuickLookWindow::previewFile(const std::wstring&) {}
void QuickLookWindow::notifyFrontendReady() {}
void QuickLookWindow::requestFallbackMediaAsync(const std::wstring&, const std::string&) {}
void QuickLookWindow::stepSiblingAsync(int) {}
void QuickLookWindow::fitWindowForContent(const std::string&, int, int, bool) {}
bool QuickLookWindow::toggleMaximize() { return false; }
bool QuickLookWindow::togglePin() { return false; }
void QuickLookWindow::setOfficeNativeViewMode(bool) {}
void QuickLookWindow::updateNativePreviewViewport(int, int, int, int) {}
void QuickLookWindow::hide() {}
bool QuickLookWindow::isVisible() const { return false; }
bool QuickLookWindow::isForegroundActive() const noexcept { return false; }
void QuickLookWindow::destroy() {}

}  // namespace tools3000::ui
