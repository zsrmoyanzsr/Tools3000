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
| `launcher.searchFiles` | `query`, `category`, `filters`, `sort`, `sortDir`, `limit`, `offset`; deferred worker query against the built-in NTFS index (`Tools3000_Service`), returns inline file/content rows. See "Inline file search" below. |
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

### GPUI v2 extensions (settings, launcher, clipboard, appearance, backups)

`settings.get` keeps all previous fields and adds the following objects. The
host always returns complete objects with defaults when keys are absent; older
GPUI clients ignore unknown fields.

| Field | Shape |
| --- | --- |
| `clipboard` | Full clipboard settings: `enabled`, `hotkey`, `maxItems`, `maxDays`, `maxImageMb`, `autoPaste`, `plainTextByDefault`, `captureImages`, `captureFiles`, `hidePinnedInOtherCategories`, `hideOnBlur`, `hideOnPaste`, `keepOpenAfterDrag`, `singleClickPaste`, `windowPositionMode` (`follow_mouse` / `remember_last` / `fixed`), `windowWidthDip`, `windowHeightDip`, `excludedApps`, `pasteQueuePasteHotkey`, `pasteQueueRecordHotkey`, `pasteQueueAutoFillHotkey`, `pasteQueueHijackCtrlV`, `pasteQueueShowOverlay`, `pasteQueueTabDelayMs`, `pinPasteHotkey`. |
| `hotkeys` | `toggleClipboard`, `toggleSearch`, `screenshot`, `pasteQueuePaste`, `pasteQueueRecord`, `pasteQueueAutoFill`, `pinPaste`, `toggleSpotlight`. |
| `spotlight` | `enabled`, `triggerHotkey`. |
| `dialogEnhancer` | `enabled`, `quickSwitch`, `autoSwitch`, `perAppMemory`, `ribbonEnabled`, `inlineSearchEnabled`, `directTypeInDialog`, `directTypeInExplorer`, `quickJumpHotkey`, `inlineSearchHotkey`. Mirrors `dialog.getConfig`. |
| `pluginList` | Array of allowed built-in modules only: `capture`, `search`, `clipboard`, `dialogenhancer`, `spotlight`. Each entry has `id`, `name`, `enabled`, `active`, `editable`, `restartRequired`, `state`, `error` (plus `version`/`isExtension`). Dropped plugins are never listed. |
| `appearance` | `{ "theme": "dark"\|"light"\|"system", "accent": "blue"\|"violet"\|"emerald"\|"amber"\|"rose", "density": "comfortable"\|"compact" }`, persisted at `/ui/appearance/*`. |
| `about` | `{ "version", "updateChannel", "configPath", "logDir", "deployDir" }`. `updateChannel` stays `local` by default. |

`clipboard.updateSettings` accepts every field shown in the `clipboard` object
above and hot-applies them (hotkeys, excluded apps, plain-text default, paste
queue options, placement mode, and pin-paste hotkey). `clipboard.query` and
`clipboard.getItem` always include `sourceApp` on every item.

New request methods (all called through `invoke_host`; unknown methods return
`{success:false,error}`):

| Method | Params | Response |
| --- | --- | --- |
| `hotkey.getAll` | `{}` | Pass-through of the host hotkey array `[{name,shortcut,registered,armed,scope,conflict,conflictType,conflictWith,...}]`. |
| `hotkey.check` | `{name,hotkey}` | Pass-through `{conflict,conflictType,conflictWith}`. |
| `hotkey.rebind` | `{name,hotkey}` | Pass-through host result; empty `hotkey` disables, failures return `{success:false,error}`. |
| `plugins.getAll` | `{}` | `{ "plugins": [...] }`; only allowed ids and never dropped plugins. |
| `plugins.setEnabled` | `{id,enabled}` | Pass-through host result. The dropped-plugin guard still rejects re-enabling removed modules with `success:false`. |
| `dialog.updateConfig` | `{enabled?,quickSwitch?,autoSwitch?,perAppMemory?,ribbonEnabled?,inlineSearchEnabled?,directTypeInDialog?,directTypeInExplorer?,quickJumpHotkey?,inlineSearchHotkey?}` | Pass-through of the dialog enhancer handler; unknown keys follow its existing behavior. |
| `spotlight.updateSettings` | `{enabled}` | Toggles the Spotlight module (boolean `enabled` only; its hotkey is rebound through `hotkey.rebind`). |
| `appearance.update` | `{theme?,accent?,density?}` | Validates enum values, persists `/ui/appearance/*`, broadcasts `appearance.changed`, returns `{success:true,appearance:{theme,accent,density}}`. Invalid input returns `{success:false,error}` without writing. |
| `app.about` | `{}` | The same object as `settings.get`'s `about`. |
| `app.openConfigDir` | `{}` | `{success,error?}` opens the config directory in Explorer. |
| `app.openLogDir` | `{}` | `{success,error?}` opens the log directory in Explorer. |
| `app.checkUpdate` | `{}` | Asynchronous; see below. |
| `config.listBackups` | `{}` | `{success,backups:[{name,sizeBytes,modifiedUnix}]}` from the config `backups/` directory (newest first). |
| `config.createBackup` | `{}` | `{success,name,error?}` copies the current in-memory config to a timestamped JSON file under the config `backups/` directory. |
| `config.restoreBackup` | `{name}` | `{success,restartRequired,error?}`. `name` must be a plain `.json` file name with no path separators or `..`. The host keeps a `pre-restore-<timestamp>.json` safety backup before restoring. Runtime settings are fully refreshed after restart; the response reports `restartRequired:true`. |
| `launcher.pin` | `{row?,rowId?,pinned}` | `{success,pinned,error?}`; persists `/search/launcherPins` as row snapshots `{path,id,title,subtitle,iconPath,action,ruleId,resultType,actionData}`. Pin identity prefers the normalized path, then id, then title. |
| `launcher.getHistory` | `{limit?}` | Asynchronous; forwards `search.getSearchHistory` on a worker thread (default/limit 30, clamped to 1..200) and returns `{success,history:[{search,searchCount?,lastSearchDate?}]}`. Entries are normalized: empty terms are dropped, duplicates are removed case-insensitively, and missing optional fields are omitted. When the search service is unavailable it resolves to `{success:false,history:[]}` without blocking the UI. |
| `launcher.recordHistory` | `{query}` | Asynchronous; forwards `search.recordSearch` on a worker thread and returns `{success,error?}`. Fire-and-forget from the launcher; failures never show UI notices. |
| `launcher.removeHistory` | `{search}` | Asynchronous; forwards `search.removeSearchHistory` on a worker thread and returns `{success,error?}`. |
| `launcher.clearHistory` | `{}` | Asynchronous; forwards `search.clearSearchHistory` on a worker thread and returns `{success,error?}`. |
| `launcher.action` | `{action,row?,rowId?,query?,url?}` | Asynchronous; see below. Actions: `runAsAdmin`, `openLocation`, `properties`, `webSearch`, `openUrl`, `copyFile`. Copy path/name stays on the GPUI side via `cx.write_to_clipboard`. |
| `clipboard.ocr` | `{id}` | Asynchronous; only `kind=="image"` items with a validated PNG blob inside `blobs/`. Returns `{success:true,text}` or `{success:false,error}`. |
| `clipboard.pinImage` | `{id, autoOcr?, autoTranslate?}` (`autoOcr` / `autoTranslate` default `false`, item `id` required and `> 0`) | Pins the clipboard image as a transient always-on-top desktop pin reusing the capture PinWindow toolbar. The host resolves the item through `ClipboardManager::resolveImageBlobPath`, requires a non-empty absolute path to an existing regular file, publishes `ActionPinImageFileEvent{path, autoOcr, autoTranslate, transientDismiss:true}`, hides the GPUI clipboard window, and returns `{success:true}`. Invalid id / missing file returns `{success:false,error}`. The pin window is created asynchronously; image decode failure creates no window. The transient pin closes on double-click or after losing foreground focus to another process (normal screenshot/F3 pins are unchanged). |
| `clipboard.exportHistory` | `{path?}` | `{success,path?,count?,cancelled?,error?}`. Without `path`, opens a native save dialog. Writes validated JSON atomically (full text plus base64 PNG blobs for images). |
| `clipboard.importHistory` | `{path?}` | `{success,imported?,skipped?,path?,cancelled?,error?}`. Without `path`, opens a native open dialog. Validates format/version/items and skips invalid entries; text, files, color and PNG image items are added through the clipboard store. |

`launcher.query` rows now carry `"pinned": bool`. For application searches
(`category` `app` or `all`, not file/bookmark or Everything routing), pinned
snapshots are placed first in pin order with `pinned:true`, followed by the
normal ranked results with duplicates removed. With an empty query, pinned rows
come first with subtitle `已固定`/`Pinned`, followed by the existing recent
list. `category=file` and `category=bookmark` are unaffected by pins.

For the GPUI host, `launcher.query` serves file queries inline: `category=file`
or explicit `file:` / `folder:` / `content:` / drive-path / `regex:` syntax no
longer returns an Everything placeholder row (`routesToEverything:false`, rows
are empty or local-only). File rows are provided by `launcher.searchFiles`.
`launcher.activate` with `{ "everything": true, "query": "..." }` (Ctrl+Enter)
still calls `openEverything` for compatibility, but the main path does not
depend on Everything.

### Inline file search (`launcher.searchFiles`)

`launcher.searchFiles` is deferred to a worker thread so cold service startup,
NTFS index queries and content extraction never block the host UI. The worker
calls the `search.queryFiles` MessageBridge handler (raw service results, no
local app/bookmark/command fusion) and maps each item to a `LauncherRow`.

Request params:

```json
{
  "query": "string",
  "category": "all|file|content",
  "filters": {
    "kind": "all|folder|doc|image|video|audio|archive|code|content",
    "time": "any|today|7d|30d|year",
    "size": "any|small|medium|large",
    "location": "string",
    "ext": "string"
  },
  "sort": "relevance|name|date|size|type",
  "sortDir": "asc|desc",
  "limit": 50,
  "offset": 0
}
```

`filters` translation to the service query: `kind` maps to `folder:` or an
`ext:` list (or `searchMode=content` for `content`); `time` maps to
`dm:today`/`dm:7d`/`dm:30d`/`dm:year`; `size` maps to `size:<10mb` /
`size:10mb..100mb` / `size:>100mb`; `location` maps to a drive token (`C:`) or
`path:"..."`; `ext` maps to `ext:`. User syntax such as `regex:`, `r:`,
`*.docx`, `ext:py`, `content:` and `c:` is preserved verbatim. Sorting
(`relevance`, `name`, `date`, `size`, `type` with `asc`/`desc`) and
`limit`/`offset` pagination happen before the response; `hasMore` is true only
when another row exists beyond the requested page. `limit` is clamped to
1..200 (0/default 50), `offset` to 0..10000. The handler also accepts
`searchMode` (`name|content|both`), `pinyinEnabled`, `matchPath`,
`caseSensitive`, `contentCustomExts`, `contentDisabledExts`, `drives`,
`excludes`, `autoStart` for direct callers.

Response:

```json
{
  "available": true,
  "status": "ready|starting|unavailable|busy|timeout|error",
  "error": "",
  "elapsedMs": 12,
  "hasMore": false,
  "rows": [ /* LauncherRow */ ]
}
```

Each file `LauncherRow` keeps the existing fields and adds `size` (uint64),
`modifiedUnixMs` (int64), `isDirectory` (bool), `extension` (string),
`kind` (`folder|doc|image|video|audio|archive|code|other`), `contentMatch`
(bool), `snippets` (`[{lineNumber,lineContent,matchOffset,matchLength}]`),
`hasPreview` (bool) and `source:"file"`. `title` is the file name, `subtitle`
the containing directory, `path` the full path, `iconPath` the original file
path (the host icon cache extracts the real icon), `action` is `open`,
`resultType` is `file` (`folder` for directories, `content` for content hits)
and `id` is `file:<path>` (stable and unique). `actionData` carries the
extended fields.

`launcher.action` runs on a worker thread so it never blocks the host UI:

- `runAsAdmin`: only `.exe`, `.lnk`, `.msi`, `.bat`, `.cmd`; `ShellExecuteExW`
  with verb `runas`. UAC cancellation or failure returns `{success:false,error}`.
- `openLocation`: a file opens `explorer.exe /select,"<path>"`; a directory opens
  directly; missing paths fail with an error.
- `properties`: `SHObjectProperties`.
- `copyFile`: copies the row path to the system clipboard as `CF_HDROP`
  (`WinUtils::copyFileToClipboard`). Empty paths, paths containing `"`, and
  missing paths fail with `{success:false,error}`.
- `webSearch`: builds the existing web-search URL from `query` (Bing fallback),
  accepts only `http`/`https`, and opens the default browser.
- `openUrl`: accepts only `http://` or `https://` and opens the default browser;
  all other schemes are rejected.

Search history (`launcher.getHistory` / `launcher.recordHistory` /
`launcher.removeHistory` / `launcher.clearHistory`) is a normalized pass-through
to the service's `search.*` handlers. The launcher UI exposes a history button
next to the search input with a dropdown (mouse click, Up/Down, Enter, Esc,
wheel, per-item delete, and clear all), records the current non-empty query
when a result is actually activated, and cycles through history with
`Ctrl+Up` / `Ctrl+Down` while restoring the original uncommitted input
(IME `marked_range` disables cycling). Quick actions: `Ctrl+Shift+Enter` runs
the selected row as administrator when supported, `Ctrl+Shift+C` copies the
selected path, `Ctrl+C` with no input text selection copies the selected file
to the clipboard, `Ctrl+1..9` activates the Nth visible row, and `Ctrl+S`
cycles sort order relevance → modified desc → modified asc.

### Built-in preview (`preview.get`)

`preview.get` is deferred to a worker thread. Request:
`{ "path": "C:\\Docs\\report.docx", "page": 0, "maxChars": 200000 }`
(`page` is zero-based and clamped by the backend).

Office documents (`docx/docm/dotx/dotm`, `xlsx/xlsm/xltx/xltm`,
`pptx/pptm/ppsx/potx/potm`, `rtf`, legacy `doc/xls/ppt/wps/et/dps`, and
`odt/ods/odp`) first attempt a headless PDF conversion through a locally
installed Office suite:

1. **LibreOffice** (`soffice.com` / `soffice.exe`, discovered from App Paths,
   `LibreOffice\UNO\InstallPath`, common install folders, or `PATH`), launched
   with `--headless`, a per-request `-env:UserInstallation` profile, and no
   visible window.
2. **GenOffice** (`%LOCALAPPDATA%\Programs\GenOffice\GenOffice.exe` with
   `resources\cli\genoffice.cjs`, `ELECTRON_RUN_AS_NODE=1`), as a fallback.

Converted PDFs are cached under `%LOCALAPPDATA%\Tools3000\preview-cache` and
rendered with the same `Windows.Data.Pdf` pipeline as normal PDFs. When local
rendering succeeds, the `kind:"office"` response keeps the direct-parser
`text` / `table` fields but also includes a `pdf` object
(`pageCount/page/width/height/imagePath/rendered`) plus
`office.renderer` (`"LibreOffice"` or `"GenOffice"`) and `office.rendered:true`.
The GPUI preview pane prefers the paged PDF image and supports previous/next
page navigation. If no local suite is installed or conversion fails, the
backend falls back to direct OOXML parsing and Windows Search IFilter text
extraction.

### Deferred host responses

A host handler may return the sentinel `{"__deferred":true}` for a non-zero
`request_id`. The adapter then does not call `t3k_gpui_host_response`
immediately; a worker completes the request later through the adapter's
generation-checked helper. If the runtime stopped/restarted or the host is
exiting, the stale completion is dropped. Currently deferred: `clipboard.ocr`
(WinRT `Windows.Media.Ocr` on a background MTA thread), `app.checkUpdate`
(polls `UpdateChecker` state after `checkAsync(true)` without blocking the UI;
returns `{success,status,message,version?,url?,error?}`), `launcher.action`,
`launcher.searchFiles`, and `preview.get`.

### Appearance event

The host broadcasts `{"event":"appearance.changed","params":{"theme":"...","accent":"...","density":"..."}}`
both once when GPUI reports `app.ready` and after every successful
`appearance.update`. Legacy WebView `appearance:changed` payloads
(`general/theme`, `accentColor`, ...) are not forwarded to GPUI as v2
appearance payloads.

### Tray menu

The native tray menu appends the current `Toggle Search` and `Toggle Clipboard`
hotkeys to their menu labels and includes a `检查更新` / `Check for Updates`
entry that triggers a forced background update check. Dropped features are not
restored by the menu.

The launcher defaults to `Toggle Search = Alt+Space`; double-tap `Ctrl` is
registered as a separate `Toggle Search Double Ctrl` hotkey, so both gestures
work simultaneously and can be customized independently in Settings > Hotkeys.
Explicit launcher hotkeys are never suppressed by fullscreen do-not-disturb
logic. The optional taskbar search pill (`/search/taskbarSearchBox`) is
disabled by default and is not created unless explicitly enabled.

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
