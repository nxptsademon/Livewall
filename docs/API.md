# API reference

This page covers:

- [Tauri commands](#tauri-commands) and [events](#events): the interface
  between the UI and the backend.
- [The renderer protocol](#renderer-protocol): backend ↔ `livewall-renderer.exe`.
- [`.livewall` packages](#livewall-packages).
- [Shader wallpapers](#shader-wallpapers).
- [HTML wallpapers](#html-wallpapers) and the `window.livewall` API.

All JSON field names are camelCase unless noted otherwise.

## Tauri commands

Typed wrappers for every command live in `src/utils/api.ts`. Arguments are
passed in camelCase from JavaScript (`monitorId`, `wallpaperIds`). A failed
command rejects with a plain string message.

### Library

| Command | Arguments | Returns |
|---|---|---|
| `list_wallpapers` | — | `Wallpaper[]` |
| `get_wallpaper` | `id` | `Wallpaper` |
| `library_facets` | — | `{ categories: string[], tags: string[], count }` |
| `import_paths` | `paths: string[]` (files or folders) | `ImportReport { imported, duplicates, failures[{path, message}] }` |
| `cancel_import` | — | — |
| `add_url` | `url` (http/https), `title?` | new wallpaper id |
| `update_wallpaper` | `id`, `patch: { title?, favorite?, category?, description?, author?, tags?, settings? }` | `Wallpaper` |
| `delete_wallpapers` | `ids` | — |
| `duplicate_wallpaper` | `id` | new wallpaper id |
| `export_wallpaper` | `id`, `destination` (`.livewall` path) | — |
| `regenerate_thumbnail` | `id` | `Wallpaper` |
| `reveal_wallpaper` | `id` | — (opens Explorer, or the browser for URLs) |

### Collections

| Command | Arguments | Returns |
|---|---|---|
| `list_collections` | — | `Collection[] { id, name, createdAt, wallpaperIds }` |
| `create_collection` | `name` | `Collection` |
| `rename_collection` | `id`, `name` | — |
| `delete_collection` | `id` | — |
| `add_to_collection` | `id`, `wallpaperIds` | — |
| `remove_from_collection` | `id`, `wallpaperIds` | — |

### Display

`monitorId` is optional. Leave it out to target every monitor, and in
mirror or span layout the shared wallpaper.

| Command | Arguments | Notes |
|---|---|---|
| `get_display_state` | — | Returns the `DisplaySnapshot` (same payload as the `display-state` event). |
| `apply_wallpaper` | `id`, `monitorId?` | Also records the wallpaper as recently used. |
| `clear_wallpaper` | `monitorId?` | |
| `set_layout` | `layout: "per_monitor" \| "mirror" \| "span"` | |
| `playback` | `action: "play" \| "pause" \| "stop" \| "restart"`, `monitorId?` | |
| `update_render_settings` | `monitorId?`, `settings: RenderSettings` | Applied live and saved as the wallpaper's settings. |
| `set_paused` | `paused` | User pause of everything (tray "Pause"). |
| `toggle_mute` | — | |
| `next_wallpaper` | — | Next wallpaper in the library by title. |
| `restart_renderer` | — | |

### Settings and system

| Command | Arguments | Returns |
|---|---|---|
| `get_settings` | — | `Settings` |
| `save_settings` | `settings` | The sanitised `Settings` actually stored |
| `get_system_info` | — | `{ version, portable, windowsBuild, windows11, dataDir, localDir, logsDir, storageDir, hardware, recommendedProfile, systemLanguage, autostart }` |
| `get_cache_usage` | — | `{ thumbnails, webview, logs, total }` in bytes |
| `clear_cache` | `kind: "thumbnails" \| "webview" \| "logs"` | Bytes freed |
| `open_folder` | `kind: "logs" \| "data" \| "storage"` | — |
| `exit_app` | — | — |

## Events

| Event | Payload | When |
|---|---|---|
| `display-state` | `DisplaySnapshot` | Any change to wallpapers, layout, monitors, pause state or renderer status |
| `library-changed` | — | The library or collections changed |
| `import-progress` | `{ total, processed, imported, duplicates, failed, current? }` | During an import |
| `settings-changed` | `Settings` | After `save_settings` |
| `renderer-error` | `string` | The renderer reported an error |

`DisplaySnapshot` fields:

- `layout`, `shared`
- `assignments`: the effective wallpaper per monitor
- `monitors`, `statuses`
- `userPaused`, `systemPaused`, `suspended`, `reasons`
- `renderer`: `{ state: "starting" | "running" | "restarting" | "failed" | "stopped", message? }`
- `adapter`, `profile`, `performance`, `muted`

## Renderer protocol

The backend starts the renderer like this:

```
livewall-renderer.exe --log-dir <dir> --webview-data <dir> --gpu auto|high-performance|power-saving
```

Messages are single JSON objects, one per line (UTF-8, `\n`-terminated).
Commands go to the renderer's stdin and events come back on its stdout.
The renderer exits when stdin closes. The definitions are in
`protocol/src/ipc.rs`; enum tags and values are snake_case.

### Commands (backend → renderer)

```jsonc
{"type":"configure","performance":{"fps_limit":60,"render_scale":0.75,"vram_budget_mb":256,"vsync":true,"gpu_preference":"auto"}}
{"type":"set_scene","scene":{"layout":"per_monitor","items":[{"monitorId":"…","source":{"kind":"video","location":"C:\\…\\wall.mp4"},"settings":{…},"state":"playing"}]}}
{"type":"set_scene","scene":{"layout":"mirror","item":{"source":{…},"settings":{…},"state":"playing"}}}
{"type":"update_settings","target":{"scope":"monitor","monitorId":"…"},"settings":{…}}
{"type":"playback","target":{"scope":"all"},"action":"pause"}
{"type":"suspend","suspension":{"all":false,"monitors":["…"]}}
{"type":"refresh"}
{"type":"shutdown"}
```

`set_scene` always carries the complete desired state. Sources whose
`source` did not change are kept and are not reloaded.

`RenderSettings`:

```jsonc
{
  "fit": "fill",                       // fill | fit | stretch | center
  "crop": {"x":0,"y":0,"width":1,"height":1},       // normalised 0..1
  "adjustments": {"brightness":0,"contrast":1,"saturation":1,"blur":0,"opacity":1},
  "playback": {"looping":true,"muted":true,"volume":0.5,"speed":1},
  "background": [0,0,0]                // sRGB letterbox / opacity colour
}
```

Ranges: brightness −1..1, contrast and saturation 0..2, blur 0..32 px,
opacity 0..1, volume 0..1, speed 0.25..4. Out-of-range values are clamped.

### Events (renderer → backend)

```jsonc
{"type":"ready","protocol":1,"adapter":{"name":"…","vendorId":4318,"deviceId":…,"dedicatedVideoMemoryMb":8192,"sharedSystemMemoryMb":16384,"software":false}}
{"type":"monitors","monitors":[{"id":"…","name":"DELL U2720Q","deviceName":"\\\\.\\DISPLAY1","rect":{"x":0,"y":0,"width":3840,"height":2160},"workArea":{…},"primary":true,"refreshRate":60,"scaleFactor":1.5}]}
{"type":"status","sources":[{"monitorIds":["…"],"location":"…","phase":"playing","message":null,"width":3840,"height":2160}]}
{"type":"desktop_reattached"}
{"type":"error","message":"…"}
```

`phase` is one of `loading`, `playing`, `paused`, `suspended`, `stopped`,
`static` or `error`. Monitor ids are stable across reboots and
reconnects, because they come from the monitor's device path.

## `.livewall` packages

A `.livewall` file is a zip archive:

```
livewall.json          manifest
content/…              wallpaper files (folder wallpapers keep their layout)
```

```json
{
  "format": 1,
  "title": "Minimal Clock",
  "kind": "web",
  "entry": "index.html",
  "category": "Built-in",
  "description": "…",
  "author": "LiveWall",
  "tags": ["html", "clock"],
  "settings": { },
  "createdAt": 0
}
```

| Field | Required | Meaning |
|---|---|---|
| `format` | yes | Package format version, currently `1` |
| `title` | yes | Display name |
| `kind` | yes | `video`, `gif`, `image`, `web`, `url` or `shader` |
| `entry` | yes | Relative path of the main file inside the package. For `url`, the address. |
| `category`, `description`, `author`, `tags` | no | Library metadata |
| `settings` | no | Default `RenderSettings` |
| `createdAt` | no | Unix time in milliseconds |

Rules enforced on import:

- `entry` must be relative, must not contain `..`, and the file must exist.
- Archive entries that would escape the target folder are rejected.
- At most 8 GiB is extracted.

A **folder** containing `livewall.json` is imported the same way, as an
unpacked package. This is the easiest way to author wallpapers: see
`wallpapers/` in the repository.

## Shader wallpapers

A shader wallpaper is an `.hlsl` file that defines:

```hlsl
float4 mainImage(float2 fragCoord)
{
    float2 uv = fragCoord / iResolution.xy;
    return float4(uv, 0.5 + 0.5 * sin(iTime), 1.0);
}
```

`fragCoord` is in pixels with the origin at the bottom-left, as in
ShaderToy. These uniforms are available:

| Name | Type | Meaning |
|---|---|---|
| `iResolution` | `float3` | Render target size in pixels (`z` = 1) |
| `iTime` | `float` | Seconds since start, scaled by playback speed |
| `iTimeDelta` | `float` | Seconds since the previous frame |
| `iFrame` | `int` | Frame counter |
| `iDate` | `float4` | Year, month (0-based), day, seconds since midnight |

GLSL-style aliases are defined so simple ShaderToy code ports easily:

- `vec2`, `vec3`, `vec4`, `mat2`, `mat3`, `mat4`
- `mix`, `fract`, `mod`

Shaders are compiled with the `ps_4_0` profile and render at the
performance profile's render scale, which is then upscaled. Alpha is
ignored. Errors are reported with line numbers that match your file.

To give the shader a library thumbnail, put an image next to it. The file
name can be `preview`, `thumbnail`, `cover` or `screenshot`, with a jpg,
jpeg, png, webp, gif or bmp extension. HTML wallpapers use the same rule.

## HTML wallpapers

Any folder with an `index.html` (or a package with `kind: "web"`) is an
HTML wallpaper. It is served from `https://wallpaper.livewall/`, so ES
modules, `fetch()` of local files and relative URLs work. Rendering uses
WebView2 (Chromium).

LiveWall injects `window.livewall` before the page's scripts run:

```js
livewall.version   // 1
livewall.playing   // false while paused (game, battery, user pause…)
livewall.settings  // RenderSettings (see above)
const off = livewall.onState(({ playing, settings }) => { … });
window.addEventListener('livewall:state', (e) => { e.detail.playing });
```

While paused, LiveWall does the following automatically:

- `requestAnimationFrame` callbacks are held, so canvas and WebGL loops stop.
- `<video>` and `<audio>` elements are paused.
- CSS animations and Web Animations are paused.

Timers (`setInterval`, `setTimeout`) are not touched. Use `onState` to stop
your own timers. Volume, mute and speed from the playback settings are
applied to media elements. Brightness, contrast, saturation, blur and
opacity are applied as CSS filters.

Tips for a light wallpaper:

- Prefer CSS transforms and opacity, which run on the compositor.
- Update text on a timer aligned to the next change, as
  `wallpapers/clock/clock.js` does, rather than every frame.
- Mouse and keyboard input do not reach wallpapers. They sit behind the
  desktop icons.
