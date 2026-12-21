#include "ui/WebViewEnvironmentManager.h"

namespace tools3000::ui {

WebViewEnvironmentManager& WebViewEnvironmentManager::instance() {
    static WebViewEnvironmentManager inst;
    return inst;
}

uint64_t WebViewEnvironmentManager::registerEnvironmentLostListener(EnvironmentLostCallback callback) {
    m_listener = std::move(callback);
    m_listenerId = m_nextListenerId++;
    return m_listenerId;
}

void WebViewEnvironmentManager::unregisterEnvironmentLostListener(uint64_t listenerId) {
    if (listenerId == m_listenerId) {
        m_listener = nullptr;
        m_listenerId = 0;
    }
}

bool WebViewEnvironmentManager::invalidateEnvironment(uint64_t expectedGeneration, const char*) {
    if (expectedGeneration != 0 && expectedGeneration != m_generation) return false;
    if (!m_listener && expectedGeneration == 0) return false;
    const uint64_t lost = m_generation;
    ++m_generation;
    if (m_listener) m_listener(lost);
    return true;
}

}  // namespace tools3000::ui
