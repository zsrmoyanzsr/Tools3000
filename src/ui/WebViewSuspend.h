#pragma once

#include <windows.h>
#include <memory>

struct ICoreWebView2;
struct ICoreWebView2Controller;

namespace tools3000::ui {

enum class WebViewSuspendOutcome {
    Suspended,
    Refused,
    Failed,
};

inline WebViewSuspendOutcome classifyWebViewSuspendCompletion(HRESULT error, BOOL successful) noexcept {
    if (FAILED(error)) return WebViewSuspendOutcome::Failed;
    return successful ? WebViewSuspendOutcome::Suspended : WebViewSuspendOutcome::Refused;
}

inline bool shouldResumeAfterSuspendCompletion(
    WebViewSuspendOutcome outcome, bool suspendStillDesired, bool abandoned) noexcept {
    return outcome == WebViewSuspendOutcome::Suspended && !suspendStillDesired && !abandoned;
}

class WebViewSuspendController final {
public:
    WebViewSuspendController();
    ~WebViewSuspendController();
    WebViewSuspendController(const WebViewSuspendController&) = delete;
    WebViewSuspendController& operator=(const WebViewSuspendController&) = delete;

    HRESULT requestSuspend(ICoreWebView2* webView, const char* surface) noexcept;
    HRESULT requestSuspend(ICoreWebView2Controller* controller, ICoreWebView2* webView) noexcept;
    HRESULT resume(ICoreWebView2* webView, const char* surface) noexcept;
    HRESULT resume(ICoreWebView2Controller* controller) noexcept;
    void reset() noexcept;
    void abandon() noexcept;

private:
    struct State;
    std::shared_ptr<State> m_state;
};

}  // namespace tools3000::ui
