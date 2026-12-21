#pragma once
// WebView2 已从产品移除。这里只保留测试仍在用的失败分类纯函数。

#include <windows.h>
#include <cstdint>
#include <functional>

namespace tools3000::ui {

enum class WebViewProcessFailureAction : uint8_t {
    IgnoreNonFatal = 0,
    ReloadOrRebuildSurface = 1,
    RebuildEnvironmentAndSurface = 2,
};

class WebViewEnvironmentManager final {
public:
    using EnvironmentLostCallback = std::function<void(uint64_t lostGeneration)>;

    static constexpr int kBrowserProcessExited = 0;
    static constexpr int kRenderProcessExited = 1;
    static constexpr int kRenderProcessUnresponsive = 2;
    static constexpr int kFrameRenderProcessExited = 3;
    static constexpr int kUtilityProcessExited = 4;
    static constexpr int kGpuProcessExited = 6;

    static constexpr WebViewProcessFailureAction classifyProcessFailure(int kind) noexcept {
        if (kind == kBrowserProcessExited) {
            return WebViewProcessFailureAction::RebuildEnvironmentAndSurface;
        }
        if (kind == kRenderProcessExited || kind == kRenderProcessUnresponsive) {
            return WebViewProcessFailureAction::ReloadOrRebuildSurface;
        }
        return WebViewProcessFailureAction::IgnoreNonFatal;
    }

    static constexpr bool isInvalidStateHresult(HRESULT hr) noexcept {
        return hr == HRESULT_FROM_WIN32(ERROR_INVALID_STATE) ||
               hr == static_cast<HRESULT>(0x80000013L) ||
               hr == HRESULT_FROM_WIN32(RPC_S_SERVER_UNAVAILABLE) ||
               hr == HRESULT_FROM_WIN32(RPC_S_CALL_FAILED) ||
               hr == RPC_E_DISCONNECTED;
    }

    static WebViewEnvironmentManager& instance();
    static bool isRuntimeInstalled() noexcept { return false; }

    uint64_t registerEnvironmentLostListener(EnvironmentLostCallback callback);
    void unregisterEnvironmentLostListener(uint64_t listenerId);
    bool invalidateEnvironment(uint64_t expectedGeneration = 0, const char* reason = "unknown");
    bool releaseEnvironmentIfIdle(uint64_t) { return false; }
    void shutdown() {}
    bool isInitializing() const noexcept { return false; }
    uint64_t currentGeneration() const noexcept { return m_generation; }
    bool hasLiveEnvironment() const noexcept { return false; }

private:
    WebViewEnvironmentManager() = default;
    uint64_t m_generation = 1;
    uint64_t m_nextListenerId = 1;
    EnvironmentLostCallback m_listener;
    uint64_t m_listenerId = 0;
};

}  // namespace tools3000::ui
