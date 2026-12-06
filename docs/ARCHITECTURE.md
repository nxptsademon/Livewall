# Architecture

LiveWall runs as two native processes:

```
┌──────────────────────────── livewall.exe ─────────────────────────────┐
│  WebView2 UI (React)  ◄── Tauri commands / events ──►  Rust backend   │
│                                                          │            │
│  library (SQLite) · settings · controller · tray · system watcher     │
└──────────────────────────────────────────────────────────┬────────────┘
                     line-delimited JSON over stdin/stdout │
┌──────────────────────── livewall-renderer.exe ───────────▼────────────┐
│  one UI thread · Direct3D 11 · Media Foundation · WIC · WebView2      │
│  wallpaper windows parented behind the desktop icons                  │
└───────────────────────────────────────────────────────────────────────┘
```

**Why two processes?** The renderer talks to GPU drivers, video decoders
and Explorer's window tree, which are the parts most likely to crash or
hang. In a separate process a crash costs one frame, not the app: the
backend restarts the renderer and sends it the current scene again. It
also keeps the always-running part small. When the UI window is closed its
WebView is destroyed, leaving only the backend (tray, watcher, database)
and the renderer in memory.

## Crates

| Crate | Path | Role |
|---|---|---|
| `livewall-protocol` | `protocol/` | Shared data model (`WallpaperKind`, `RenderSettings`, `PerformanceConfig`, monitors) and the IPC messages. Has no platform code. |
| `livewall-core` | `core/` | Platform-independent backend logic: SQLite library, settings and performance profiles, the display model, the auto-pause policy, import scanning, `.livewall` packages and cache maintenance. Fully unit-tested on any OS. |
| `livewall-renderer` | `renderer/` | The wallpaper renderer (Windows only). |
| `livewall` | `src-tauri/` | The Tauri application: commands, controller, renderer supervisor, tray, notifications and Windows integrations (`src-tauri/src/windows`, mounted as `platform`). |

The frontend lives in `src/` (React, TypeScript, Tailwind, Framer Motion,
zustand).

## Renderer

### Event loop

The renderer has a single UI thread that sleeps in
`MsgWaitForMultipleObjectsEx` on a high-resolution waitable timer. The
timer is armed only for the earliest deadline any source has (the next
video frame, the next GIF frame, the next shader tick). With a still image,
a paused wallpaper or a covered desktop there is no deadline at all, and the
thread wakes only for window messages or commands. That is how idle CPU
stays near zero.

Other threads never touch renderer state. The stdin reader, Media
Foundation callbacks and decoder workers send a `Signal` over a channel
and post a wake-up message to the UI thread (`events.rs`).

### Sources

| Kind | Implementation |
|---|---|
| Image | Decoded off-thread with WIC into a mipmapped texture. Presented once, then costs nothing. |
| GIF | Frames are composed off-thread, with disposal rules applied. If they fit in the VRAM budget, each frame is uploaded once as an immutable texture and playback only switches views. Otherwise frames stream through a small bounded queue into one dynamic texture. |
| Video | Media Foundation Media Engine in frame-server mode. DXVA decodes on the GPU and `TransferVideoFrame` copies GPU→GPU; pixels never reach system memory. |
| Shader | HLSL compiled off-thread, rendered at `render_scale` into an offscreen target at the frame-rate limit. |
| HTML / URL | One WebView2 controller per surface window. Local folders are mapped to the virtual host `https://wallpaper.livewall/`. A bootstrap script provides `window.livewall` and gates `requestAnimationFrame`, media and CSS animations while paused. |

GPU sources output a texture. The compositor (`gpu.rs`) draws it into each
surface's flip-model swap chain with one pixel shader. That pass applies
the fit mode, crop, brightness, contrast, saturation, opacity and
background, plus a separable blur when one is set. A surface is redrawn
only when its source produced a new frame or its settings changed.

### Scenes and slots

The backend always sends a complete `Scene`, which is per-monitor, mirror
or span. `scene.rs` turns it into *slots* (one source plus the screen
rectangles it covers). The renderer diffs the new slots against the
current ones, so a source whose spec did not change is reused without
reloading. Mirror decodes once and presents on every monitor. Span
presents one source across the bounding box of all monitors.

### Desktop attachment

`desktop.rs` handles both of Explorer's layouts:

- **Classic (Windows 10 – Windows 11 23H2):** message `0x052C` makes
  `Progman` create a `WorkerW` behind the icons. Wallpapers are children of
  that `WorkerW`.
- **Raised desktop (Windows 11 24H2+):** wallpapers are children of
  `Progman`, placed in z-order directly below `SHELLDLL_DefView`.

Explorer rebuilds this hierarchy more often than you might expect. Each of
these can hide the wallpaper host, stack another window in front of ours,
replace the host with a new window, or destroy our windows along with it:

- switching virtual desktops (Windows 11 slides to each desktop's own
  wallpaper);
- changing the system wallpaper;
- display changes;
- Explorer restarts.

The renderer keeps itself attached without polling.

**Events** (`desktop_watch.rs`, `surface.rs`). All of these only *request* a
check:

- WinEvent hooks on Explorer's process report when `Progman`, the icon view
  or the wallpaper host is created, destroyed, shown, hidden, re-stacked,
  cloaked or uncloaked.
- Registry change notifications on Explorer's `VirtualDesktops` keys fire
  on every virtual desktop switch. Windows 11 keeps them under
  `Explorer\VirtualDesktops`, Windows 10 under
  `Explorer\SessionInfo\<session>\VirtualDesktops`.
- `WM_SETTINGCHANGE` with `SPI_SETDESKWALLPAPER`.
- The desktop becoming the foreground window (clicking the desktop,
  leaving Task View, Win+D), and Explorer's full-screen overlays opening or
  closing. Explorer rearranges the desktop behind those overlays without
  an event of its own, so these get a second check once the closing
  animation has finished.
- The `TaskbarCreated` broadcast (Explorer restarted).
- Display changes.
- `WM_DESTROY` on one of our windows.

**Scheduling** (`attach::Guard`):

- Bursts are merged into one check 30 ms after the first event.
- After a repair, one follow-up check runs once Explorer's transition
  animation has finished.
- If Explorer undoes a repair four times in a row, checks pause for 3 s.
- If the desktop is missing (Explorer is restarting), the lookup is
  retried with backoff.

**Repair** (`attach::plan`). A check compares the real window state with
the desired state and applies only the differences:

- shows a host that Explorer hid;
- moves live windows into a new host with `SetParent`;
- restacks them below the icons;
- recreates only windows that were destroyed.

A moved window keeps its swap chain, its video keeps playing and its web
page stays loaded, so the move is not visible. When nothing is wrong, a
check changes nothing, and it does not even message Explorer.
`DesktopReattached` is reported whenever the host changed.

Monitor changes (`WM_DISPLAYCHANGE`, DPI and work-area changes) are
coalesced, re-enumerated and reported as `Monitors`.

### Suspension

`Suspend` lists the monitors whose desktop is not visible. Surfaces there
are hidden, and sources that are shown only on suspended monitors stop
decoding entirely. A paused (not suspended) wallpaper keeps its last frame
on screen and costs nothing.

## Backend

### Renderer supervisor (`src-tauri/src/renderer`)

- Spawns `livewall-renderer.exe` (no console window) with the log
  directory, the WebView2 profile directory and the GPU preference.
- A reader thread forwards renderer events. A writer thread serialises
  commands.
- On an unexpected exit it restarts with exponential backoff (1, 2, 4 then 8 s
  between attempts). After 5 failures within 2 minutes it gives up and reports `Failed`
  to the UI, where the user can retry. A run of 60 s counts as stable and
  clears the failure history.
- `stop()` sends `Shutdown` and kills the process after 3 s. The renderer
  also exits by itself when stdin closes, so a wallpaper can never outlive
  the app.

### Controller (`src-tauri/src/controller.rs`)

The controller owns the desired display state: the layout, per-monitor
assignments and the shared wallpaper for mirror and span. It also owns the
user pause, mute and the latest system conditions. After any change,
`sync()` computes the scene, suspension and performance configuration.
It sends only what differs from the last message the renderer accepted.
After a renderer restart (`Ready`) everything is resent.

Persistence is coalesced. A saver thread writes the display state and
per-wallpaper settings to SQLite 400 ms after the last change (or after
at most 2 s), so dragging a slider does not hit the disk on every step.

### System watcher (`src-tauri/src/windows/system.rs`)

The watcher is entirely event-driven:

- A hidden message window receives `WM_POWERBROADCAST` (AC/DC, battery
  saver, battery percentage, display on/off) and `WM_WTSSESSION_CHANGE`
  (lock, remote session).
- WinEvent hooks report foreground changes, minimise and restore,
  move/size, and cloaking. Location changes are hooked only for the
  foreground thread.
- Cloaking events are what make virtual desktops work. A desktop switch
  doesn't hide or minimise the previous desktop's windows; it *cloaks*
  them, after the foreground change has already been reported. Cloaked
  windows never count as covering a monitor.
- Explorer's shell overlays (Task View, Alt+Tab, the virtual desktop
  switcher) are full-screen windows that can stay around after closing.
  Only real Explorer application windows (File Explorer) count as covering.
- While a window covers a monitor, its thread is hooked for hide/destroy,
  so the wallpaper resumes the moment that window goes away. These hooks
  are scoped to the covering windows' threads and removed afterwards.
- Every change in coverage is logged with the windows responsible
  (`desktop covered windows=[...]`).
- Bursts of events are coalesced with a 150 ms timer before the window
  layout is evaluated.

The raw conditions go to `core::autopause`, which decides between:

- **Occlusion:** a fullscreen or maximised window, a locked session or the
  display being off. The affected monitors are suspended.
- **Policy:** battery, battery saver, low battery, remote desktop or a
  game. Wallpapers pause but stay visible.

Games are detected from a user-editable list of executable names and from
exclusive fullscreen (`SHQueryUserNotificationState`).

### Library (`core/src/database`, `core/src/wallpapers`)

SQLite runs in WAL mode with one connection behind a mutex. Every
statement is short. The schema is versioned by `migrations.rs`.

Import scans files and folders, copies them into the storage folder when
"copy on import" is enabled, de-duplicates by content fingerprint and
creates thumbnails. Video thumbnails and metadata come from Media
Foundation, images from WIC. HTML and shader thumbnails come from a preview
image next to the entry file. Imports run on the blocking thread pool,
report progress and can be cancelled.

### Tray and windows

The tray menu shows pause, mute, next, the 8 most recent wallpapers and
exit. Menu updates always run on the main thread. When minimise-to-tray is
enabled, closing the window destroys it, which frees the WebView. Opening
it again from the tray creates a fresh window in well under a second.

## Frontend

- **Stores (zustand):** `settings`, `display` (the snapshot pushed by the
  backend), `library` (items, filters, selection) and `ui`.
- **Events:** the backend pushes `display-state`, `library-changed` and
  `import-progress`, so the UI never polls.
- **Rendering cost:** cards use `content-visibility: auto`, so off-screen
  cards are skipped. Hover previews start after 450 ms and only for the
  card under the pointer. Slider changes are throttled to 50 ms before
  reaching the renderer.
- **Look:** Windows 11 Mica (on Windows 11) behind a translucent UI,
  light and dark themes, and the system or a custom accent colour.

## Extending LiveWall

- **New wallpaper kind:**
  1. Add a variant to `WallpaperKind` (protocol).
  2. Add a source in `renderer/src/sources` that implements `GpuSource`,
     or follow the web source if it hosts its own windows.
  3. Add its metadata and thumbnail handling in `core/src/wallpapers`.
  4. Add a badge in `src/components/library/kinds.tsx`.
- **New pause condition:** add a field to `SystemConditions` and a reason
  to `PauseReason` in `core/src/autopause.rs`, then report it from the
  watcher.
- **Sharing / marketplace:** `.livewall` packages are versioned zip files
  with a manifest (see [API.md](API.md#livewall-packages)). Downloads
  would go through the same import path as local files.
- **Protocol changes:** bump `PROTOCOL_VERSION`. The backend checks it in
  `Ready`.
