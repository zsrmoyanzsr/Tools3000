#ifndef T3K_GPUI_H
#define T3K_GPUI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define T3K_GPUI_ABI_VERSION 1u

enum {
    T3K_GPUI_CAP_LAUNCHER = 1u << 0,
    T3K_GPUI_CAP_CLIPBOARD = 1u << 1,
    T3K_GPUI_CAP_SETTINGS = 1u << 2
};

enum {
    T3K_GPUI_WINDOW_LAUNCHER = 0u,
    T3K_GPUI_WINDOW_CLIPBOARD = 1u,
    T3K_GPUI_WINDOW_SETTINGS = 2u
};

/* Zero means accepted. Positive values are non-fatal states; negative values are errors. */
enum {
    T3K_GPUI_OK = 0,
    T3K_GPUI_ALREADY_STARTED = 1,
    T3K_GPUI_INVALID_ARGUMENT = -1,
    T3K_GPUI_ABI_MISMATCH = -2,
    T3K_GPUI_NOT_STARTED = -3,
    T3K_GPUI_NOT_READY = -4,
    T3K_GPUI_ALREADY_STOPPED = -5,
    T3K_GPUI_INVALID_UTF8 = -6,
    T3K_GPUI_INVALID_JSON = -7,
    T3K_GPUI_INTERNAL_ERROR = -8,
    T3K_GPUI_TIMEOUT = -9
};

typedef struct T3kGpuiHostV1 T3kGpuiHostV1;

typedef void (*T3kGpuiReadyFn)(uint32_t capabilities, void* userdata);
typedef void (*T3kGpuiFatalFn)(int32_t code, const char* utf8, uint32_t len, void* userdata);
typedef void (*T3kGpuiVisibilityFn)(uint32_t kind, int32_t visible, void* userdata);
typedef void (*T3kGpuiStoppedFn)(int32_t exit_code, void* userdata);
typedef void (*T3kGpuiQuitFn)(void* userdata);

/*
 * Async host request. Return zero when the request has been accepted/copied.
 * Complete it later with t3k_gpui_host_response(). request_id == 0 denotes a
 * fire-and-forget event and has no response.
 */
typedef int32_t (*T3kGpuiHostInvokeFn)(
    uint64_t request_id,
    const char* method_utf8, uint32_t method_len,
    const char* params_utf8, uint32_t params_len,
    void* userdata);

/*
 * Versioned host callback table. struct_size must be at least sizeof(T3kGpuiHostV1).
 * All strings are UTF-8 and valid only for the duration of the callback. The host
 * must copy them before returning. Callbacks normally run on the GPUI runtime
 * thread (start failure callbacks run on the start caller). They must be
 * non-blocking, must not throw across C ABI, and must not call
 * t3k_gpui_wait_stopped().
 */
struct T3kGpuiHostV1 {
    uint32_t struct_size;
    uint32_t abi_version;
    void* userdata;
    T3kGpuiReadyFn on_ready;
    T3kGpuiFatalFn on_fatal;
    T3kGpuiVisibilityFn on_visibility;
    T3kGpuiStoppedFn on_stopped;
    T3kGpuiQuitFn on_quit_requested;
    T3kGpuiHostInvokeFn invoke_host;
};

/* Returns T3K_GPUI_ABI_VERSION. */
int32_t t3k_gpui_abi_version(void);

/*
 * Non-blocking. Starts one dedicated GPUI UI thread without opening daily windows.
 * Repeated calls return T3K_GPUI_ALREADY_STARTED. The callback table is copied.
 */
int32_t t3k_gpui_start(const T3kGpuiHostV1* host);

/* Convenience commands. Return values report queue acceptance, not window visibility. */
int32_t t3k_gpui_toggle_launcher(void);
int32_t t3k_gpui_toggle_clipboard(void);
int32_t t3k_gpui_show_settings(void);
int32_t t3k_gpui_hide_launcher(void);
int32_t t3k_gpui_hide_clipboard(void);
int32_t t3k_gpui_hide_settings(void);

/*
 * Thread-safe, non-blocking host -> GPUI JSON. The buffer is copied before return.
 * Canonical forms:
 *   {"cmd":"launcher.show","params":{...}}
 *   {"event":"clipboard.updated","params":{...}}
 * Top-level fields other than cmd/event are also accepted as params.
 * Commands may be queued before start. Invalid UTF-8/JSON is rejected.
 */
int32_t t3k_gpui_post_event(const char* utf8, uint32_t len);

/* Completes a request previously passed to invoke_host. Body is UTF-8 JSON or empty. */
int32_t t3k_gpui_host_response(
    uint64_t request_id, int32_t status, const char* utf8, uint32_t len);

/* Idempotent. Requests graceful GPUI shutdown without joining the caller. */
int32_t t3k_gpui_request_stop(void);

/*
 * Waits for the terminal runtime state with a timeout. Never joins the GPUI thread and
 * never calls host code, so it cannot deadlock with a host callback.
 */
int32_t t3k_gpui_wait_stopped(uint32_t timeout_ms);

#ifdef __cplusplus
}
#endif

#endif /* T3K_GPUI_H */
