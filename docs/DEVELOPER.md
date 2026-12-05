# Developer guide

Read [ARCHITECTURE.md](ARCHITECTURE.md) first for the big picture, and
[BUILD.md](BUILD.md) for toolchain setup.

## Repository layout

```
protocol/          shared data model and renderer IPC messages
core/              platform-independent backend (SQLite, settings, policies, import)
renderer/          livewall-renderer.exe (Direct3D 11, Media Foundation, WebView2)
src-tauri/         livewall.exe: Tauri app, commands, controller, tray
  src/commands/    Tauri commands, one file per area
  src/windows/     Windows integrations (autostart, system watcher, media)
  src/renderer/    renderer process supervisor
src/               React frontend
  components/      UI building blocks (ui/, library/, display/)
  pages/           Library, Display, Settings
  store/           zustand stores
  hooks/           backend events, theme, drag and drop
  i18n/            English, Russian, Uzbek
  utils/           API wrappers, types, formatting, actions
wallpapers/        built-in sample wallpapers (unpacked packages)
scripts/           icon generation, renderer and portable packaging
docs/              documentation
```

## Running in development

On Windows:

```bash
npm install
npm run app:dev
```

`app:dev` builds a debug renderer, then starts `tauri dev`, which runs Vite
on port 1420 with hot reload and the backend in debug mode. After changing
renderer code, restart the renderer from **Settings → Renderer → Restart
renderer**, or restart `app:dev`.

To work on the UI alone in a browser, run `npm run dev`. Calls into the
backend fail without Tauri, so this is useful for layout work only.

### Logs

Logs go to `%LOCALAPPDATA%\LiveWall\logs` (or `.\data\logs` in portable
mode). `livewall.*.log` comes from the app and `renderer.*.log` from the
renderer. Both roll daily and keep 7 files. Set the level with
`LIVEWALL_LOG`, using `tracing` filter syntax:

```bash
set LIVEWALL_LOG=debug,livewall_renderer=trace
```

### Portable data for testing

Create an empty `portable.flag` next to the built `livewall.exe`. All data
then goes to `data\` beside it, which keeps test runs away from your real
library.

## Tests

```bash
cargo test -p livewall-protocol -p livewall-core
```

The core tests cover:

- database migrations, queries and collections
- settings round-trips and sanitising
- the display model and its translation to scenes
- the auto-pause policy
- import scanning
- package export and import, including unpacked folders and packages
  without a manifest
- cache eviction

They run on any OS. Put new logic in `core` whenever it does not need a
Windows API, so it can be tested the same way.

Before pushing:

```bash
cargo fmt --all
cargo clippy --workspace -- -D warnings
npm run typecheck
```

From Linux, check the Windows crates with
`cargo xwin clippy --workspace --target x86_64-pc-windows-msvc`.

## Conventions

### Rust

- **No polling.** Wait on events, such as window messages, WinEvent hooks,
  power notifications, channels or waitable timers. A loop that wakes up
  on a fixed interval to "check" something is a bug.
- **No blocking on the main thread.** Tauri commands that touch the disk
  or the database run on the blocking pool through `commands::blocking`.
  Tray and menu updates are marshalled with `run_on_main_thread`.
- **Errors.** `core` returns `core::Error`; commands return
  `CommandResult<T>`, which serialises to a plain string for the UI.
  Errors are logged with `tracing` where they are handled, not where they
  are created.
- **Unsafe code.** Keep it to the smallest scope that needs it, and leave
  a comment when an invariant is not obvious from the Windows
  documentation.
- **Renderer threads.** Only the UI thread touches Direct3D, windows and
  sources. Worker threads communicate through `Signal`s.

### Frontend

- Components are function components with hooks. Shared state lives in a
  zustand store, and components select only the slices they need.
- Every user-visible string goes through `useT()` / `tr()`. Add a key to
  `src/i18n/en.ts`; TypeScript then requires it in `ru.ts` and `uz.ts`.
- Colours come from the semantic tokens in `src/index.css` (`bg-surface`,
  `text-muted`, `accent`…), so both themes and the accent colour work
  automatically.
- Keep continuous UI updates cheap. Throttle anything that reaches the
  backend while a slider is dragged, and avoid layout-affecting animations
  on large lists.

### Git

Each commit should build and pass tests. Write commit messages in the
imperative ("Add span layout"), with a body that explains why when it is
not obvious.

## Common tasks

### Adding a setting

1. Add the field with a default to the right struct in
   `core/src/settings/mod.rs`. Settings files from older versions keep
   loading thanks to `#[serde(default)]`. Clamp the value in `sanitized()`.
2. Mirror the field in `src/utils/types.ts`.
3. Add the control to `src/pages/SettingsPage.tsx` and the strings to the
   i18n files.
4. Act on the change in `Controller::settings_changed` or in
   `commands::settings::save_settings`.

### Adding a Tauri command

1. Write the function in the matching `src-tauri/src/commands/*.rs` file.
2. Register it in `generate_handler!` in `src-tauri/src/lib.rs`.
3. Add a typed wrapper in `src/utils/api.ts`.

### Adding a renderer command

1. Add the variant to `Command` (or `Event`) in `protocol/src/ipc.rs`, and
   bump `PROTOCOL_VERSION` if older renderers would misread it.
2. Handle it in `renderer/src/app.rs`.
3. Send it from the controller. Keep the "send only what changed" rule in
   `Controller::sync`.

### Adding a translation

Copy `src/i18n/en.ts` to a new file, translate it, and register it in
`src/i18n/index.ts` (`LANGUAGES`). For tray and notification strings, add
a table in `src-tauri/src/i18n.rs`.

## Debugging the renderer

- Run `livewall-renderer.exe` by hand and type protocol lines into its
  stdin to drive it without the app (see [API.md](API.md#renderer-protocol)):

  ```
  {"type":"set_scene","scene":{"layout":"mirror","item":{"source":{"kind":"image","location":"C:\\Users\\me\\Pictures\\a.jpg"},"settings":{},"state":"playing"}}}
  ```

- **Desktop attachment** has to be tested by hand on Windows. With
  `LIVEWALL_LOG=debug,livewall_renderer=debug`, the log shows every
  reported desktop change and every repair (`repairing desktop
  attachment`). Check that the wallpaper stays on screen and keeps
  playing in each of these cases:

  - Switch virtual desktops with Win+Ctrl+Left/Right, with and without a
    different background per desktop (Windows 11).
  - Switch away from a desktop that has a maximized window. The wallpaper
    must resume on the new desktop.
  - Restart Explorer: `taskkill /f /im explorer.exe`, then run
    `explorer.exe`.
  - Unplug and reconnect a monitor, and change the display scale.
  - Change the Windows wallpaper or run a slideshow.

  The decision logic itself (`renderer/src/attach.rs`) is covered by unit
  tests that run on any OS.
