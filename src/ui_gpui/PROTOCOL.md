# Tools3000 GPUI JSON protocol v1

All strings crossing `t3k_gpui.h` are UTF-8. JSON is copied at the ABI boundary.
The GPUI runtime starts without a daily window. Each window module advertises
its capability bit when its window is implemented; the launcher uses bit 0
(`T3K_GPUI_CAP_LAUNCHER`).

## Host → GPUI

`t3k_gpui_post_event` accepts a command or event object:

```json
{"cmd":"launcher.show","params":{}}
{"event":"clipboard.updated","params":{"requestId":12}}
```

`params` must be an object when present. For compatibility, fields beside `cmd`
or `event` are treated as `params` when `params` is absent.

| Kind | Name | Params / semantics |
| --- | --- | --- |
| command | `launcher.show` / `launcher.toggle` / `launcher.hide` | No HWND. Host captures foreground/warmup before show. |
| event | `launcher.results` | `requestId`, `rows`, `everythingAvailable`; completes a prior `launcher.query`. |
| command | `clipboard.show` / `clipboard.toggle` / `clipboard.hide` | Host captures the paste target before show. |
| event | `clipboard.updated` | Clipboard manager changed; refresh only visible UI. Settings-change payloads include fields such as `windowWidthDip` / `singleClickPaste` and are applied without re-fetching settings. |
| command | `settings.show` / `settings.hide` | `windowId="settings"`. |
| command | `settings.navigate` | `windowId="settings"`, `page`. |
| event | `appearance.changed` | Appearance payload; acknowledged by the settings skeleton until the theme PR. |
| command | `shutdown` | Graceful runtime shutdown. |

Commands may be posted before `t3k_gpui_start`; they remain queued until the
GPUI consumer starts. During `Stopping`/terminal states, new messages are
rejected with `T3K_GPUI_NOT_READY`.

## GPUI → host

UI modules call `Bridge::request(method, params)` for asynchronous work. The
runtime invokes `T3kGpuiHostV1.invoke_host` with a nonzero `request_id`; the host
must copy the method/params before returning zero (accepted), then complete the
request in any order with:

```c
t3k_gpui_host_response(request_id, status, utf8_json, utf8_json_len);
```

An empty response body is represented as JSON `null`. A response for an unknown
or already-completed id is ignored by the bridge.

| Request methods | Params |
| --- | --- |
| `launcher.query` | `query`, `category`; host returns `LauncherQueryResult` via `HostResponse`. |
| `launcher.activate` | `rowId`, a complete `LauncherRow` DTO, or `{ "everything": true, "query": "original input" }` for Ctrl+Enter; host returns `LauncherActivationResult` via `HostResponse`. The launcher hides only when `should_hide_after_activation` approves the result. |
| `clipboard.getSettings` | Empty object; returns the full clipboard settings DTO. |
| `clipboard.query` | Clipboard list query/filter payload. |
| `clipboard.getItem` | Clipboard item id. |
| `clipboard.pasteItem` | Clipboard item id; host owns the saved paste target. |
| `clipboard.openLocation` | Clipboard item id; host reveals the file/image location and returns `{ "success": boolean }`. |
| `clipboard.togglePin` | Clipboard item id. |
| `clipboard.deleteItem` | Clipboard item id. |
| `settings.get` | Settings key/page payload. |
| `settings.update` | Settings section/key/value payload. |

Fire-and-forget events use `request_id == 0` and the same `invoke_host` callback:

| Event | Params |
| --- | --- |
| `window.visibility` | `kind`, `windowId`, `visible`. |
| `app.ready` | `capabilities`; also delivered through `on_ready`. |
| `app.stopped` | `exitCode`; also delivered through `on_stopped`. |
| `app.quitRequested` | Empty object; also delivered through `on_quit_requested`. |

`on_fatal` is reserved for runtime initialization/panic failures. Host callbacks
must only copy/post data to the Win32 main thread; they must not touch GPUI
objects, block, throw across C ABI, or call `t3k_gpui_wait_stopped`.
