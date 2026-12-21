#include "ui/TrayWindow.h"

namespace tools3000::ui {

TrayWindow& TrayWindow::instance() {
    static TrayWindow inst;
    return inst;
}

void TrayWindow::preload(HINSTANCE) {}

void TrayWindow::show(HINSTANCE, int x, int y) {
    m_anchor = {x, y};
    m_showTimeTick = GetTickCount64();
    m_visible.store(true);
}

void TrayWindow::setContentSize(int, int) {}
void TrayWindow::markFrameReady(bool) {}

void TrayWindow::hide() {
    m_visible.store(false);
    m_lastHideTimeTick.store(GetTickCount64());
}

bool TrayWindow::isVisible() const { return m_visible.load(); }

void TrayWindow::destroy() { hide(); }

}  // namespace tools3000::ui
