# Installing LiveWall

## Requirements

- Windows 10 version 1809 or later, or Windows 11 (64-bit).
- A Direct3D 11 capable GPU. Without one LiveWall falls back to the WARP
  software rasterizer, which works but uses more CPU.
- Microsoft Edge WebView2 Runtime. It ships with Windows 11 and current
  Windows 10; the installer downloads it if it is missing.
- For HEVC (H.265) or AV1 videos: the matching codec extension from the
  Microsoft Store. H.264, VP9 (WebM) and most other formats work out of the
  box.

## Installer (recommended)

1. Run `LiveWall_<version>_x64-setup.exe`.
2. It installs for the current user only and needs no administrator rights.
3. LiveWall starts and installs three sample wallpapers.

An MSI (`LiveWall_<version>_x64_en-US.msi`) is also provided for managed
deployment.

## Portable

1. Extract `LiveWall-<version>-portable-x64.zip` anywhere, such as a USB drive.
2. Run `LiveWall.exe`.

All data stays in the `data` folder next to the executable. Delete
`portable.flag` to switch to the normal per-user locations.

## Where data is stored

| What | Installed | Portable |
|---|---|---|
| Settings (`settings.json`), library (`library.db`) | `%APPDATA%\LiveWall` | `.\data` |
| Imported wallpapers | `%LOCALAPPDATA%\LiveWall\library` (configurable) | `.\data\library` |
| Thumbnails, web wallpaper data | `%LOCALAPPDATA%\LiveWall\cache` | `.\data\cache` |
| Logs | `%LOCALAPPDATA%\LiveWall\logs` | `.\data\logs` |

**Settings → Library & storage** and **Settings → Cache** show the exact
paths and let you change or clear them.

## Uninstalling

Use **Settings → Apps → Installed apps → LiveWall → Uninstall**. Your
library and settings are kept in the folders above. Delete them for a
complete removal. On exit LiveWall restores your normal Windows wallpaper.

## Troubleshooting

- **The wallpaper does not appear:** open **Settings → Renderer** and click
  **Restart renderer**. If it still fails, open the logs from the same page.
- **A video shows an error:** the format probably needs a codec extension,
  as listed above.
- **A website stays blank:** some sites block embedding or need a login.
  Download the site as an HTML wallpaper instead.
- **High GPU use:** choose the **Low** or **Balanced** performance profile
  or lower the frame-rate limit.
