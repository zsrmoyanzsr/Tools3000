#pragma once

#ifdef TOOLS3000_ENABLE_GPUI

#include <windows.h>
#include <shellapi.h>

#include <nlohmann/json.hpp>

#include <atomic>
#include <chrono>
#include <cstdint>
#include <functional>
#include <string>
#include <string_view>
#include <utility>

#include "../../ui_gpui/include/t3k_gpui.h"
#include "../../clipboard/ClipboardManager.h"
#include "../ipc/MessageBridge.h"
#include "../events/MainThreadDispatcher.h"
#include "../logger/Logger.h"

namespace tools3000::core::gpui {

enum class GpuiMode {
    Win32,
    Auto,
    Gpui,
};

// Owns the process-wide GPUI runtime boundary. All Win32 work originating from
// the GPUI callback thread is copied and deferred to MainThreadDispatcher.
class GpuiHostAdapter final {
public:
    using HostRequestHandler = std::function<nlohmann::json(
        std::uint64_t requestId, const std::string& method, const nlohmann::json& params)>;

    static GpuiHostAdapter& instance() {
        static GpuiHostAdapter adapter;
        return adapter;
    }

    GpuiHostAdapter(const GpuiHostAdapter&) = delete;
    GpuiHostAdapter& operator=(const GpuiHostAdapter&) = delete;

    void configure(GpuiMode mode, HostRequestHandler handler) {
        m_mode = mode;
        m_handler = std::move(handler);
    }

    // Uses the same case-insensitive --flag=value convention as the existing
    // command line parser. Invalid values fail closed to the Win32 baseline.
    static GpuiMode parseCommandLineMode() {
        int argc = 0;
        LPWSTR* argv = CommandLineToArgvW(GetCommandLineW(), &argc);
        if (!argv) return GpuiMode::Auto;
        GpuiMode result = GpuiMode::Auto;
        for (int i = 1; i < argc; ++i) {
            constexpr std::wstring_view prefix = L"--gpui=";
            const std::wstring_view argument(argv[i]);
            if (argument.size() <= prefix.size() ||
                _wcsnicmp(argument.data(), prefix.data(), static_cast<int>(prefix.size())) != 0) {
                continue;
            }
            const std::wstring_view value = argument.substr(prefix.size());
            if (_wcsicmp(value.data(), L"win32") == 0) result = GpuiMode::Win32;
            else if (_wcsicmp(value.data(), L"auto") == 0) result = GpuiMode::Auto;
            else if (_wcsicmp(value.data(), L"gpui") == 0) result = GpuiMode::Gpui;
            else result = GpuiMode::Win32;
        }
        LocalFree(argv);
        return result;
    }

    static const char* modeName(GpuiMode mode) noexcept {
        switch (mode) {
        case GpuiMode::Win32: return "win32";
        case GpuiMode::Auto: return "auto";
        case GpuiMode::Gpui: return "gpui";
        }
        return "win32";
    }

    void start(HWND messageWindow) {
        if (m_mode == GpuiMode::Win32 || m_started.load(std::memory_order_acquire)) return;
        if (!messageWindow || !m_handler) {
            recordFailure("GPUI host initialization prerequisites are missing");
            return;
        }
        if (t3k_gpui_abi_version() != T3K_GPUI_ABI_VERSION) {
            recordFailure("GPUI ABI version mismatch");
            return;
        }

        m_messageWindow = messageWindow;
        const std::uint64_t generation = nextGeneration();
        m_ready.store(false, std::memory_order_release);
        m_failed.store(false, std::memory_order_release);
        m_started.store(true, std::memory_order_release);
        T3kGpuiHostV1 host{};
        host.struct_size = sizeof(host);
        host.abi_version = T3K_GPUI_ABI_VERSION;
        host.userdata = this;
        host.on_ready = &onReady;
        host.on_fatal = &onFatal;
        host.on_visibility = &onVisibility;
        host.on_stopped = &onStopped;
        host.on_quit_requested = &onQuitRequested;
        host.invoke_host = &invokeHost;

        MessageBridge::instance().registerEventPusher("gpui", [](const std::string& name, const nlohmann::json& params) {
            const char* mapped = nullptr;
            if (name == "clipboard:updated" || name == "clipboard:settingsChanged") mapped = "clipboard.updated";
            else if (name == "settings:navigate") mapped = "settings.navigate";
            else if (name == "appearance:changed" && params.is_object() &&
                     params.contains("theme") && params.contains("accent") && params.contains("density")) {
                mapped = "appearance.changed";
            }
            if (!mapped) return;
            const nlohmann::json envelope = {{"event", mapped}, {"params", params}};
            const std::string body = envelope.dump();
            if (body.size() > UINT32_MAX) return;
            (void)t3k_gpui_post_event(body.data(), static_cast<std::uint32_t>(body.size()));
        });

        const int32_t status = t3k_gpui_start(&host);
        if (status != T3K_GPUI_OK && status != T3K_GPUI_ALREADY_STARTED) {
            m_started.store(false, std::memory_order_release);
            MessageBridge::instance().unregisterEventPusher("gpui");
            recordFailure("t3k_gpui_start failed: " + std::to_string(status));
        } else {
            LOG_INFO("GPUI host runtime starting: mode={}, generation={}", modeName(m_mode), generation);
        }
    }

    void stop() noexcept {
        if (!m_started.exchange(false, std::memory_order_acq_rel)) return;
        m_exiting.store(true, std::memory_order_release);
        m_ready.store(false, std::memory_order_release);
        m_pendingLauncherShow.store(false, std::memory_order_release);
        m_capabilities.store(0, std::memory_order_release);
        (void)nextGeneration();
        m_clipboardTarget.store(nullptr, std::memory_order_release);
        MessageBridge::instance().unregisterEventPusher("gpui");
        // Phase 1 is non-blocking. Phase 2 only waits for the runtime's
        // terminal state: wait_stopped never calls host code, and the runtime
        // fails pending host requests before publishing on_stopped. The host
        // message loop has already ended, so no main-thread handler can be
        // in flight here. The runtime wakes the dedicated GPUI thread through
        // the same Windows quit mechanism used by GPUI itself. Keep the wait
        // bounded so a stuck GPUI thread still cannot block process exit.
        constexpr std::int32_t shutdownTimeoutMs = 3'000;
        const auto stopStarted = std::chrono::steady_clock::now();
        const int32_t requested = t3k_gpui_request_stop();
        if (requested != T3K_GPUI_OK && requested != T3K_GPUI_ALREADY_STOPPED) {
            LOG_ERROR("GPUI request_stop failed: {}", requested);
        }
        const int32_t stopped = t3k_gpui_wait_stopped(shutdownTimeoutMs);
        if (stopped != T3K_GPUI_OK) {
            LOG_ERROR("GPUI did not stop within {}ms: {}", shutdownTimeoutMs, stopped);
        } else {
            const auto elapsedMs = std::chrono::duration_cast<std::chrono::milliseconds>(
                std::chrono::steady_clock::now() - stopStarted).count();
            LOG_INFO("GPUI stop completed in {}ms", elapsedMs);
        }
    }

    GpuiMode mode() const noexcept { return m_mode; }

    bool canUse(std::uint32_t capability) const noexcept {
        return m_mode != GpuiMode::Win32 && !m_exiting.load(std::memory_order_acquire) &&
               (m_capabilities.load(std::memory_order_acquire) & capability) == capability;
    }

    bool showSettings(std::string_view page = {}) {
        if (!route(T3K_GPUI_CAP_SETTINGS, "settings")) return false;
        int32_t status = t3k_gpui_show_settings();
        if (status != T3K_GPUI_OK) {
            routeRejected("settings.show", status);
            return false;
        }
        if (!page.empty()) {
            const nlohmann::json event = {
                {"event", "settings.navigate"},
                {"params", {{"windowId", "settings"}, {"page", page}}},
            };
            const std::string body = event.dump();
            status = t3k_gpui_post_event(body.data(), static_cast<std::uint32_t>(body.size()));
            if (status != T3K_GPUI_OK) {
                routeRejected("settings.navigate", status);
                return true;  // The settings window is already owned by GPUI.
            }
        }
        return true;
    }

    bool toggleLauncher() {
        if (m_mode == GpuiMode::Gpui) {
            const bool exiting = m_exiting.load(std::memory_order_acquire);
            const bool ready = m_ready.load(std::memory_order_acquire);
            const bool failed = m_failed.load(std::memory_order_acquire);
            if (!exiting && !ready && !failed) {
                m_pendingLauncherShow.store(true, std::memory_order_release);
                if (!m_ready.load(std::memory_order_acquire)) return true;
                if (!m_pendingLauncherShow.exchange(false, std::memory_order_acq_rel)) {
                    return true;
                }
            }
        }
        if (!route(T3K_GPUI_CAP_LAUNCHER, "launcher")) return false;
        const int32_t status = t3k_gpui_toggle_launcher();
        if (status != T3K_GPUI_OK) {
            routeRejected("launcher.toggle", status);
            return false;
        }
        return true;
    }

    bool navigateSettings(const nlohmann::json& params) {
        if (!route(T3K_GPUI_CAP_SETTINGS, "settings")) return false;
        const nlohmann::json event = {
            {"event", "settings.navigate"},
            {"params", params},
        };
        const std::string body = event.dump();
        const int32_t status = t3k_gpui_post_event(body.data(), static_cast<std::uint32_t>(body.size()));
        if (status != T3K_GPUI_OK) {
            routeRejected("settings.navigate", status);
            return false;
        }
        return true;
    }

    bool hideLauncher() {
        if (!route(T3K_GPUI_CAP_LAUNCHER, "launcher")) return false;
        const int32_t status = t3k_gpui_hide_launcher();
        if (status != T3K_GPUI_OK) {
            routeRejected("launcher.hide", status);
            return false;
        }
        return true;
    }

    bool toggleClipboard() {
        if (!route(T3K_GPUI_CAP_CLIPBOARD, "clipboard")) return false;
        int32_t status = T3K_GPUI_OK;
        const bool visible = m_clipboardVisible.load(std::memory_order_acquire);
        if (visible) {
            const HWND previousTarget = m_clipboardTarget.load(std::memory_order_acquire);
            // Optimistically publish the hide before the next toggle can race
            // the GPUI visibility callback.
            m_clipboardVisible.store(false, std::memory_order_release);
            m_clipboardTarget.store(nullptr, std::memory_order_release);
            status = t3k_gpui_hide_clipboard();
            if (status != T3K_GPUI_OK) {
                m_clipboardVisible.store(true, std::memory_order_release);
                m_clipboardTarget.store(previousTarget, std::memory_order_release);
            }
        } else {
            // Capture before the GPUI show/toggle command can take focus.
            m_clipboardTarget.store(capturePasteTarget(), std::memory_order_release);
            // Avoid overwriting the saved target if a second toggle arrives
            // before the GPUI visibility callback is delivered.
            m_clipboardVisible.store(true, std::memory_order_release);
            status = t3k_gpui_toggle_clipboard();
            if (status != T3K_GPUI_OK) {
                m_clipboardVisible.store(false, std::memory_order_release);
                m_clipboardTarget.store(nullptr, std::memory_order_release);
            }
        }
        if (status != T3K_GPUI_OK) {
            routeRejected("clipboard.toggle/hide", status);
            return false;
        }
        return true;
    }

    bool showClipboard() {
        if (!route(T3K_GPUI_CAP_CLIPBOARD, "clipboard")) return false;
        if (m_clipboardVisible.load(std::memory_order_acquire)) return true;
        m_clipboardTarget.store(capturePasteTarget(), std::memory_order_release);
        m_clipboardVisible.store(true, std::memory_order_release);
        const nlohmann::json command = {{"cmd", "clipboard.show"}, {"params", nlohmann::json::object()}};
        const std::string body = command.dump();
        const int32_t status = t3k_gpui_post_event(
            body.data(), static_cast<std::uint32_t>(body.size()));
        if (status != T3K_GPUI_OK) {
            m_clipboardVisible.store(false, std::memory_order_release);
            m_clipboardTarget.store(nullptr, std::memory_order_release);
            routeRejected("clipboard.show", status);
            return false;
        }
        return true;
    }

    bool hideClipboard() {
        if (!route(T3K_GPUI_CAP_CLIPBOARD, "clipboard")) return false;
        const bool wasVisible = m_clipboardVisible.load(std::memory_order_acquire);
        const HWND previousTarget = m_clipboardTarget.load(std::memory_order_acquire);
        m_clipboardVisible.store(false, std::memory_order_release);
        m_clipboardTarget.store(nullptr, std::memory_order_release);
        const int32_t status = t3k_gpui_hide_clipboard();
        if (status != T3K_GPUI_OK) {
            m_clipboardVisible.store(wasVisible, std::memory_order_release);
            m_clipboardTarget.store(previousTarget, std::memory_order_release);
            routeRejected("clipboard.hide", status);
            return false;
        }
        return true;
    }

    HWND clipboardPasteTarget() const noexcept {
        return m_clipboardTarget.load(std::memory_order_acquire);
    }

    void requestQuit() noexcept {
        const HWND window = m_messageWindow;
        if (window) PostMessageW(window, WM_CLOSE, 0, 0);
    }

    std::uint64_t generation() const noexcept {
        return m_generation.load(std::memory_order_acquire);
    }

    // Completes a request whose handler returned the deferred sentinel
    // ({"__deferred":true}) from a worker thread. The response is dropped if
    // the runtime stopped/restarted or the host is exiting so an old worker
    // can never complete a request belonging to a newer generation.
    static bool completeDeferred(std::uint64_t requestId, std::uint64_t generation,
                                 int32_t status, const nlohmann::json& body) noexcept {
        if (requestId == 0) return false;
        auto& self = instance();
        if (generation != self.generation() || self.m_exiting.load(std::memory_order_acquire) ||
            !self.m_started.load(std::memory_order_acquire)) {
            return false;
        }
        complete(requestId, status, body);
        return true;
    }

    static void complete(std::uint64_t requestId, int32_t status, const nlohmann::json& body) noexcept {
        if (requestId == 0) return;
        try {
            const std::string encoded = body.dump();
            if (encoded.size() > UINT32_MAX) {
                status = T3K_GPUI_INVALID_ARGUMENT;
                (void)t3k_gpui_host_response(requestId, status, "null", 4);
                return;
            }
            (void)t3k_gpui_host_response(
                requestId, status, encoded.data(), static_cast<std::uint32_t>(encoded.size()));
        } catch (...) {
            (void)t3k_gpui_host_response(requestId, T3K_GPUI_INTERNAL_ERROR, "null", 4);
        }
    }

private:
    GpuiHostAdapter() : m_mode(GpuiMode::Auto) {}

    std::uint64_t nextGeneration() noexcept {
        return m_generation.fetch_add(1, std::memory_order_acq_rel) + 1;
    }

    static HWND capturePasteTarget() noexcept {
        HWND foreground = GetForegroundWindow();
        if (!foreground) return nullptr;
        DWORD processId = 0;
        (void)GetWindowThreadProcessId(foreground, &processId);
        if (processId == GetCurrentProcessId()) return nullptr;
        return clipboard::ClipboardManager::normalizeValidTargetHwnd(foreground, nullptr);
    }

    bool route(std::uint32_t capability, std::string_view window) {
        if (canUse(capability)) return true;
        if (m_mode == GpuiMode::Gpui) {
            LOG_ERROR("GPUI strict mode cannot serve {}: capabilities=0x{:X}, exiting={}",
                      window, m_capabilities.load(std::memory_order_acquire),
                      m_exiting.load(std::memory_order_acquire));
        }
        return false;
    }

    void routeRejected(std::string_view operation, int32_t status) {
        if (m_mode == GpuiMode::Gpui) {
            LOG_ERROR("GPUI strict mode rejected {}: {}", operation, status);
        } else {
            LOG_WARN("GPUI {} rejected ({}); using Win32 fallback", operation, status);
        }
    }

    void recordFailure(const std::string& message) {
        m_capabilities.store(0, std::memory_order_release);
        m_ready.store(false, std::memory_order_release);
        m_failed.store(true, std::memory_order_release);
        m_pendingLauncherShow.store(false, std::memory_order_release);
        (void)nextGeneration();
        if (m_mode == GpuiMode::Gpui) LOG_ERROR("GPUI fatal: {}", message);
        else LOG_WARN("GPUI unavailable; using Win32 fallback: {}", message);
    }

    static void onReady(std::uint32_t capabilities, void* userdata) noexcept {
        if (!userdata) return;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        self.m_capabilities.store(capabilities, std::memory_order_release);
        self.m_ready.store(true, std::memory_order_release);
        const bool showPending = self.m_pendingLauncherShow.exchange(false, std::memory_order_acq_rel);
        try {
            LOG_INFO("GPUI ready: capabilities=0x{:X}", capabilities);
        } catch (...) {}
        if (showPending) {
            try {
                MainThreadDispatcher::instance().postDeferred([]() {
                    auto& adapter = GpuiHostAdapter::instance();
                    if (adapter.m_started.load(std::memory_order_acquire) &&
                        !adapter.m_exiting.load(std::memory_order_acquire)) {
                        (void)adapter.toggleLauncher();
                    }
                });
            } catch (...) {}
        }
    }

    static void onFatal(int32_t code, const char* utf8, std::uint32_t len, void* userdata) noexcept {
        if (!userdata) return;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        std::string message;
        try {
            if (utf8 && len > 0) message.assign(utf8, len);
        } catch (...) {}
        self.m_capabilities.store(0, std::memory_order_release);
        self.m_ready.store(false, std::memory_order_release);
        self.m_failed.store(true, std::memory_order_release);
        self.m_pendingLauncherShow.store(false, std::memory_order_release);
        (void)self.nextGeneration();
        const GpuiMode mode = self.m_mode;
        try {
            MainThreadDispatcher::instance().postDeferred([mode, code, message = std::move(message)]() {
                if (mode == GpuiMode::Gpui) {
                    LOG_ERROR("GPUI fatal: code={}, message={}", code, message);
                } else {
                    LOG_WARN("GPUI failed; using Win32 fallback: code={}, message={}", code, message);
                }
            });
        } catch (...) {}
    }

    static void onVisibility(std::uint32_t kind, std::int32_t visible, void* userdata) noexcept {
        if (!userdata) return;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        if (kind == T3K_GPUI_WINDOW_CLIPBOARD) {
            self.m_clipboardVisible.store(visible != 0, std::memory_order_release);
            if (!visible) self.m_clipboardTarget.store(nullptr, std::memory_order_release);
        }
    }

    static void onStopped(std::int32_t exitCode, void* userdata) noexcept {
        if (!userdata) return;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        self.m_capabilities.store(0, std::memory_order_release);
        self.m_ready.store(false, std::memory_order_release);
        self.m_failed.store(true, std::memory_order_release);
        self.m_pendingLauncherShow.store(false, std::memory_order_release);
        (void)self.nextGeneration();
        try {
            MainThreadDispatcher::instance().postDeferred([exitCode]() {
                if (exitCode == 0) LOG_INFO("GPUI runtime stopped");
                else LOG_ERROR("GPUI runtime stopped with exit code {}", exitCode);
            });
        } catch (...) {}
    }

    static void onQuitRequested(void* userdata) noexcept {
        if (!userdata) return;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        const HWND window = self.m_messageWindow;
        if (window) PostMessageW(window, WM_CLOSE, 0, 0);
    }

    static std::int32_t invokeHost(
        std::uint64_t requestId,
        const char* methodUtf8, std::uint32_t methodLen,
        const char* paramsUtf8, std::uint32_t paramsLen,
        void* userdata) noexcept {
        if (!userdata || !methodUtf8 || (paramsLen > 0 && !paramsUtf8)) return T3K_GPUI_INVALID_ARGUMENT;
        auto& self = *static_cast<GpuiHostAdapter*>(userdata);
        try {
            std::string method(methodUtf8, methodLen);
            std::string params(paramsUtf8 ? paramsUtf8 : "", paramsLen);
            const std::uint64_t generation = self.generation();
            const bool posted = MainThreadDispatcher::instance().postDeferred([
                &self, requestId, generation, method = std::move(method), params = std::move(params)]() {
                if (generation != self.generation() || self.m_exiting.load(std::memory_order_acquire)) {
                    GpuiHostAdapter::complete(requestId, T3K_GPUI_NOT_READY,
                                              {{"success", false}, {"error", "GPUI host generation is no longer active"}});
                    return;
                }
                try {
                    const nlohmann::json parsed = nlohmann::json::parse(params.empty() ? "{}" : params);
                    if (!parsed.is_object()) {
                        GpuiHostAdapter::complete(requestId, T3K_GPUI_INVALID_ARGUMENT,
                                                  {{"success", false}, {"error", "params must be an object"}});
                        return;
                    }
                    const nlohmann::json result = self.m_handler(requestId, method, parsed);
                    if (requestId != 0 && result.is_object() &&
                        result.contains("__deferred") && result["__deferred"].is_boolean() &&
                        result["__deferred"].get<bool>()) {
                        return;  // The handler owns completion from its worker.
                    }
                    GpuiHostAdapter::complete(requestId, T3K_GPUI_OK, result);
                } catch (const std::exception& error) {
                    GpuiHostAdapter::complete(requestId, T3K_GPUI_INTERNAL_ERROR,
                                              {{"success", false}, {"error", error.what()}});
                } catch (...) {
                    GpuiHostAdapter::complete(requestId, T3K_GPUI_INTERNAL_ERROR,
                                              {{"success", false}, {"error", "unknown host request failure"}});
                }
            });
            if (!posted) {
                return T3K_GPUI_NOT_READY;
            }
            return T3K_GPUI_OK;
        } catch (...) {
            return T3K_GPUI_INTERNAL_ERROR;
        }
    }

    GpuiMode m_mode;
    HostRequestHandler m_handler;
    HWND m_messageWindow = nullptr;
    std::atomic<bool> m_started{false};
    std::atomic<bool> m_ready{false};
    std::atomic<bool> m_failed{false};
    std::atomic<bool> m_pendingLauncherShow{false};
    std::atomic<bool> m_exiting{false};
    std::atomic<bool> m_clipboardVisible{false};
    std::atomic<std::uint32_t> m_capabilities{0};
    std::atomic<std::uint64_t> m_generation{0};
    std::atomic<HWND> m_clipboardTarget{nullptr};
};

}  // namespace tools3000::core::gpui

#endif  // TOOLS3000_ENABLE_GPUI
