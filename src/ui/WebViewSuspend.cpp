#include "ui/WebViewSuspend.h"

namespace tools3000::ui {

struct WebViewSuspendController::State {};

WebViewSuspendController::WebViewSuspendController() : m_state(std::make_shared<State>()) {}
WebViewSuspendController::~WebViewSuspendController() = default;

HRESULT WebViewSuspendController::requestSuspend(ICoreWebView2*, const char*) noexcept {
    return E_POINTER;
}
HRESULT WebViewSuspendController::requestSuspend(ICoreWebView2Controller*, ICoreWebView2*) noexcept {
    return E_POINTER;
}
HRESULT WebViewSuspendController::resume(ICoreWebView2*, const char*) noexcept {
    return E_POINTER;
}
HRESULT WebViewSuspendController::resume(ICoreWebView2Controller*) noexcept {
    return E_POINTER;
}
void WebViewSuspendController::reset() noexcept {}
void WebViewSuspendController::abandon() noexcept {}

}  // namespace tools3000::ui
