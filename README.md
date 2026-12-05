# LiveWall

Lightweight live wallpapers for Windows 10 and 11.

LiveWall puts videos, GIFs, images, HTML pages, websites and GPU shaders
behind your desktop icons. It is built to stay out of the way: rendering
runs on the GPU in a small native process, everything is event-driven,
and wallpapers pause by themselves while you game, work fullscreen or run
on battery.

- **Formats:** MP4, WebM, AVI, MOV, MKV, M4V, WMV · GIF · PNG, JPG, JPEG,
  WebP, BMP · local HTML wallpapers · live websites · HLSL shaders ·
  `.livewall` packages.
- **Playback:** play, pause, stop, restart, loop, mute, volume, speed;
  brightness, contrast, saturation, blur, opacity, crop; fill, fit,
  stretch or center.
- **Multi-monitor:** a wallpaper per monitor, the same one on all (mirror)
  or one stretched across all (span), with independent playback and
  hot-plug support.
- **Library:** gallery with hover previews, search, favorites, recently
  used, categories, collections, tags and sorting; drag-and-drop and
  folder import; rename, duplicate, export, delete; fullscreen preview and
  an info panel.
- **Auto pause:** fullscreen apps, maximized windows, games, battery,
  battery saver, low battery, remote desktop, locked session and display
  off. Wallpapers resume as soon as the condition ends.
- **Startup and tray:** launch with Windows, restore wallpapers, silent
  start, minimize to tray; pause, mute, next and recent wallpapers from the
  tray.
- **Private:** no telemetry, no analytics, no accounts. Everything stays on
  your PC.

## Performance

| | |
|---|---|
| Idle CPU | Near zero. Nothing polls: the renderer sleeps until a frame is due or Windows reports a change. |
| Rendering | Direct3D 11 with flip-model swap chains; only surfaces that changed are drawn. |
| Video | Media Foundation hardware decoding straight into GPU textures. |
| Frame pacing | High-resolution waitable timer with a configurable frame-rate cap and render scale. |
| Gaming | Wallpapers freeze and the GPU is left alone while a game runs. |
| Memory | Closing the window destroys its WebView; the tray-only state costs a few MB. |

## Install

Download the installer (`LiveWall_x.y.z_x64-setup.exe`), the MSI, or the
portable zip from the releases page. See [docs/INSTALL.md](docs/INSTALL.md).

## Build

```bash
npm install
npm run app:build
```

Prerequisites and cross-compiling from Linux are covered in
[docs/BUILD.md](docs/BUILD.md).

## Documentation

- [Installation guide](docs/INSTALL.md)
- [Build instructions](docs/BUILD.md)
- [Developer guide](docs/DEVELOPER.md)
- [Architecture](docs/ARCHITECTURE.md)
- [API reference](docs/API.md): commands, events, the renderer protocol, packages, shaders and HTML wallpapers

## License

MIT. See [LICENSE](LICENSE).
