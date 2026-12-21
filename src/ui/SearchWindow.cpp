#include "ui/SearchWindow.h"
#include "ui/NativeCommandWindow.h"
#include "core/logger/Logger.h"

namespace tools3000::ui {

SearchWindow& SearchWindow::instance() {
    static SearchWindow inst;
    return inst;
}

void SearchWindow::preload(HINSTANCE) {}

void SearchWindow::show(HINSTANCE) {
    auto& launcher = NativeCommandWindow::instance();
    if (!launcher.isVisible()) launcher.toggleSearch();
}

void SearchWindow::hide() {}
void SearchWindow::minimize() {}
bool SearchWindow::isVisible() const { return false; }
bool SearchWindow::isMinimized() const { return false; }
bool SearchWindow::isForegroundActive() const { return false; }
void SearchWindow::destroy() { m_hwnd = nullptr; }
void SearchWindow::setWindowSize(int, int, bool) {}
std::pair<int, int> SearchWindow::getWindowSize() const { return {640, 58}; }
void SearchWindow::setMaximized(bool maximized) { m_isMaximized.store(maximized); }
void SearchWindow::toggleMaximized() { m_isMaximized.store(!m_isMaximized.load()); }
void SearchWindow::setPinned(bool pinned) { m_isPinned.store(pinned); }
void SearchWindow::dragMove() {}
void SearchWindow::showSystemMenu(int, int) {}
void SearchWindow::focusSearchIfVisible() {}
void SearchWindow::applyFolderScope(const std::string&) {}
void SearchWindow::markFirstPaintReady(bool) {}
void SearchWindow::triggerQuickLookForSelection(bool) {}
void SearchWindow::syncQuickLookForSelection() {}
void SearchWindow::stepQuickLookSelection(int) {}

}  // namespace tools3000::ui
