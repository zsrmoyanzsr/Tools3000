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
| `clipboard.query` | Clipboard list query/filter payload. Image entries may include `imagePath`, an absolute path to an existing PNG inside the host clipboard blob directory. |
| `clipboard.getItem` | Clipboard item id. Image details use the same optional host-validated `imagePath` field. |
| `clipboard.pasteItem` | Clipboard item id; host owns the saved paste target. |
| `clipboard.togglePin` | Clipboard item id. |
| `clipboard.deleteItem` | Clipboard item id. |
| `clipboard.openLocation` | Clipboard item id (`{id}`); opens Explorer at the file/image location and returns `{success,error?}`. |
| `settings.get` | Settings key/page payload. |
| `settings.update` | Settings section/key/value payload. |
| `settings.updateWindowGeometry` | `{x,y,width,height,dpi}` physical-pixel settings-window geometry. Persisted without activation when the window hides; fire-and-forget. |

The host adapter accepts these concrete request bodies:

`imagePath` is added only after the host resolves the item through
`ClipboardManager::resolveImageBlobPath`, verifies the canonical file remains
under the clipboard `blobs/` directory, and confirms it is an existing regular
PNG file. Missing, traversing, reparse-point, or otherwise invalid paths are
omitted. Older responses without the field remain valid; GPUI falls back to
metadata when the path is absent or asynchronous image decoding fails.

| Request | Params / response |
| --- | --- |
| `launcher.activate` | `{rowId}` or a complete row DTO; `{everything:true,query}` invokes Everything. Response is `{status,action,shouldHide,message}` with camelCase status values (`activated`, `failed`, `noOp`, `notFound`, `hostRequired`). |
| `settings.get` | No params. Response is the canonical `SettingsState` object with `general`, `clipboard`, `search`, `capture`, `hotkeys`, and optional `windowGeometry`. |
| `settings.update` | `{method,params}`. `method` is restricted to `general.updateSettings`, `clipboard.updateSettings`, `search.saveSettings`, `capture.updateSettings`, or `hotkey.rebind`; the response is that handler's JSON result. |
| `settings.updateWindowGeometry` | All five integer fields are required. Coordinates must be within ±1,000,000; width 720..16384; height 540..16384; DPI 24..960. Invalid input returns `{success:false,error}` without writing. Success returns `{success:true}` after `ConfigManager::mergePatch` to `/ui/settingsWindow`; unknown sibling keys are preserved. This method is explicitly separate from the `settings.update` whitelist. |
| `app.quit` | Empty object. Requests normal host shutdown through the Win32 message window; may also be sent fire-and-forget. |

`launcher.query` returns the complete `LauncherQueryResult` JSON in its host
response; the host does not truncate the result to the Win32 visible-row limit.
Unknown methods return `{success:false,error}` rather than terminating the host.

`windowGeometry` is omitted when no complete valid placement is saved. Reads
clamp dimensions to the ranges above and DPI to 24..960; coordinates outside
the safe range invalidate the saved placement. Missing/invalid `dpi` defaults
to 96. On first show, GPUI scales the saved physical-pixel geometry from its
saved DPI to the destination monitor DPI when it intersects a monitor work
area; otherwise it centers the default 860×640 window on the current display.
Placement is clamped to the work area and applied with `SWP_NOACTIVATE`.
Close, `settings.hide`, and other hide-only paths capture the outer bounds and
asynchronously deduplicate `settings.updateWindowGeometry`; none quits the app.

For `clipboard.pasteItem`, `autoPaste:false` is copy-only and never hides the
clipboard window. The host captures the paste target before showing GPUI and
hides only after a successful paste when `hideAfter` applies (defaulting from
the `hideOnPaste` setting).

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
