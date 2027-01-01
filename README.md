<div align="center">

<img src="assets/branding/app-icon.png" width="112" height="112" alt="Docklume app icon">

# Docklume

> [!IMPORTANT]
> **🌟 100% Open Source & Free** — the full source code is public in this repo under the [GPL-3.0 license](LICENSE). If it helps you, [⭐ star this repo](https://github.com/sadiqtbh/DockLume/stargazers) — it really helps other people find it.

<div align="center">

[![GitHub stars](https://img.shields.io/github/stars/sadiqtbh/DockLume?style=for-the-badge&logo=github)](https://github.com/sadiqtbh/DockLume/stargazers)

</div>


**Your desktop, beautifully docked.**

A smooth, magnifying dock with a Dynamic Island, a Side Dock and built-in tray panels for Windows 11. Native, light and free.

![Version](https://img.shields.io/badge/version-1.1.7-0284c7?style=flat-square)
![Platform](https://img.shields.io/badge/Windows%2011-x64-0f1b3d?style=flat-square)
![Price](https://img.shields.io/badge/price-free-0f1b3d?style=flat-square)
![License](https://img.shields.io/badge/license-GPL--3.0-6b7280?style=flat-square)
![winget](https://img.shields.io/badge/winget-SadiqTbh.DockLume-0078D4?style=flat-square&logo=windows&logoColor=white)

<a href="https://apps.microsoft.com/detail/9MXSLBM2XVFP">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="https://get.microsoft.com/images/en-us%20light.svg">
    <img src="https://get.microsoft.com/images/en-us%20light.svg" width="161" height="44" alt="Get it from Microsoft">
  </picture>
</a>

Install with winget:

```powershell
winget install SadiqTbh.DockLume
```

Or install from the Microsoft Store source: `winget install --id 9MXSLBM2XVFP --source msstore`

[**Website**](https://docklume.click/) · [**Microsoft Store**](https://apps.microsoft.com/detail/9MXSLBM2XVFP) · [**Features**](https://docklume.click/features/) · [**Press kit**](https://docklume.click/presskit/) · [**Contact**](mailto:hello@docklume.click)

Developed by Yeasin Arafat Sadiq · [sadiqtbh.dev](https://sadiqtbh.dev)

</div>

---

## What's new in 1.1.7

| | Feature | What it does |
|---|---|---|
| 🏝️ | **Dynamic Island Notification Morph** | A new notification look: the island flows open into the notification and settles back when it is done, so alerts appear right where you are already looking. |
| 🔅 | **Brightness & Volume HUD** | A slim, transparent brightness and volume display that slides up into place from below and fades in, without covering your work. |
| 📐 | **Side Dock customization** | Put the Side Dock on any edge (bottom, top, left or right) and give it its own size, gap, magnification, auto-hide, running indicators, bounce and animation speed. |
| 📏 | **Taskbar Height Resize** | Set the Windows 11 taskbar to Small, Normal or Large from Settings, live. Windows default puts back the size it had before, and so does uninstalling. |
| 🕙 | **13 Clock Styles** | Thirteen clock faces for the Dynamic Island. Every clock style card in Settings comes to life when you point at it. |
| 🎵 | **20 Lyric Styles** | Twenty lyric animations for the Dynamic Island, each shown moving in Settings when you hover over it. |

<div align="center">

<img src="assets/screenshots/store-02-notification-morph.png" width="880" alt="Notifications that flow from the Dynamic Island">

<img src="assets/screenshots/store-03-brightness-volume-hud.png" width="880" alt="Slim transparent brightness and volume HUD">

</div>

<div align="center">

<img src="assets/screenshots/store-04-side-dock-themes.png" width="880" alt="Main Dock and Side Dock, tailored to you, in dark and light themes">

<img src="assets/screenshots/store-05-taskbar-height-resize.png" width="880" alt="Resize the Windows 11 taskbar live from Settings">

</div>

<div align="center">

<img src="assets/screenshots/store-06-clock-styles.png" width="880" alt="13 clock styles for the Dynamic Island, previewed live in Settings">

</div>

---

## Start

Open **Docklume.exe**. This is one downloadable EXE containing both the native dock and Settings. It extracts a SHA256-checked, versioned runtime under `%LOCALAPPDATA%/Docklume`, then opens Settings and starts the dock. Internally the dock and Settings run as separate processes; Settings can close while the dock remains running. The launcher requires .NET Framework 4.x, and Settings requires Microsoft Edge WebView2 Runtime (normally included in Windows 11).

Right-click the dock for Settings or Quit. Quit restores the Windows taskbar. The extracted native `docklume.exe --restore` also restores it. Docklume starts with Windows from its first run, without opening Settings; turn that off under Settings → General. Configuration is stored under `%APPDATA%/Docklume/config.json`.

## Customize

- Choose any of four screen edges. Icons remain upright and scale down to fit the primary display, including the hover envelope and DPI scale.
- Choose System, Light, Dark or Midnight; control glass transparency, tint opacity, corner roundness and shadow. Windows transparency and energy saver preferences take precedence.
- Adjust dock height, icon size (24–128 px), space between icons, the gap from the screen edge, magnification, auto-hide, running indicators, recent apps and optional minimized-window thumbnails.
- Reduce motion disables magnification, bounce, genie and sliding. Genie is bottom-only.
- Pick one of the built-in themes in Settings → Themes, or fine-tune your own in Custom style: tint color, transparency, blur, roundness, border (glass, solid or none), top highlight and running indicator (dot, bar or line).
- Give any dock app its own icon in Settings → App Icons. PNG and ICNS (.icns) files are supported; Reset to default brings back the app's own icon. Custom icons are copied to `%APPDATA%/Docklume/icons`.
- Click-through empty areas lets clicks pass through the dock's background to the windows behind it.
- System tray (Settings → Dock → System tray, all on by default): after a divider at the end of the dock, a "^" button for the notification area's hidden icons, the network and the volume (click to open their panels, scroll to change the volume). The panels get a small close button at their corner. Each item has its own switch.
- Side Dock (optional, off by default): a second dock with its own apps, for extra room. It can go on any edge (bottom, top, left or right) with its own size, gap from the edge, magnification, auto-hide, running indicators, bounce and animation speed. It shows only on the desktop, fades away while an app window is in use and never shrinks other windows. Move apps between the docks in Settings → Dock or from an app's dock menu.
- Turn the Dynamic Island on or off in Settings → Dynamic Island (on by default).
- No built-in Downloads or Recycle Bin entries. English UI only. Website and email links are in About.

This styles Docklume's own windows, not the Explorer taskbar. Multi-monitor selection is not implemented; the primary monitor is used.

## Native Dynamic Island

Dynamic Island is a Docklume-owned native renderer. It starts only when the Dynamic Island switch is on (the default) and at least one Island module is enabled and does not require injection, Explorer hooks, or a companion app. The Island supports all six screen positions, size scaling, hover expansion, clock, battery, volume, media, clipboard previews, and opt-in weather. It uses Windows media sessions for album artwork, scrolling track titles, a seek bar, and previous/play-pause/next controls when the current player publishes those controls.

The initial pill is compact. Media and clipboard activity expand it into the corresponding native view; hover exposes dashboard views such as the calendar. Reduce motion turns off the renderer’s transition springs. Weather sends only coordinates you enter in Settings to a public weather service, and only while Weather is enabled. The Docklume settings UI controls enabled modules and writes the Island configuration atomically.

Weather is opt-in. Enter latitude and longitude in degrees. Only those coordinates are sent to https://api.open-meteo.com; Docklume does not automatically discover your location. Refresh is every 15 minutes while the panel is visible, with a 15-second request timeout. Failed requests show unavailable, never fabricated data. Temperature is Celsius. Open-Meteo's free endpoint is for non-commercial use; a commercial distribution needs an appropriate provider agreement and endpoint change. Weather data attribution: Open-Meteo, CC BY 4.0 (https://open-meteo.com/en/docs and https://open-meteo.com/en/terms).

## Notification island limitation

The notification island is separate from the optional persistent status panel. It is hidden with no animation or polling timer when idle. It shows only new Windows toast notifications, queues at most five, dismisses on click, suppresses itself in full-screen apps, and hides message content by default. In-app banners cannot be mirrored.

**Notification mirroring works without the MSIX package.** An app installed with the setup program has no package identity, but Windows 11 still grants it notification access and lets it read the list; only the change event needs identity, so Docklume watches the time Windows notes for each app's last notification instead. While Windows' Do not disturb is on, banners are held back unless "Pause during Do not disturb" is off (Settings, Dynamic Island, Notifications).

Use `scripts/build-msix.ps1` to prepare a package from the portable payload. Sign using your own publisher certificate before deployment. No private certificate is included in the source or distribution. The package declares media-control, network and notification-listener capabilities.

## Source Code

DockLume is open source. The complete source code is available in this repository under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only, with the original MIT notices retained). You are welcome to read it, build it, and modify it under the terms of that license.

Contributions, bug reports and feature ideas are welcome: open an [issue](https://github.com/sadiqtbh/DockLume/issues) or a pull request, or email [hello@docklume.click](mailto:hello@docklume.click).

## Build

Install Node.js/npm, the Rust stable x86_64-pc-windows-gnu toolchain, GCC/MinGW (gcc, windres, strip on PATH), and LLVM/MinGW with C++/WinRT headers. Set `DOCKLUME_CPP_COMPILER` to its `clang++.exe`, then run `scripts/build-release.ps1 -OutputDirectory <folder>` from PowerShell. It builds the Settings frontend, Rust binaries, native Island renderer, and the single-EXE launcher. To change the app icon, run `python scripts/make_icon.py assets/brand/docklume-source.png` (Pillow, NumPy and SciPy; the source must have a transparent background); it regenerates the .ico files, brand PNGs, the Settings logo and every MSIX logo from that one image. Source is under crates/, apps/ and launcher/; the historical extraction folder name is not app branding.

The combined distribution is GPL-3.0-only, with original MIT notices retained. Upstream snapshots, attribution and exact porting scope are in the third-party folder and THIRD-PARTY-NOTICES.txt. Private signing material, build caches and test profiles are excluded.

The current build includes the supplied MIT Dynamic Island renderer, adapted to a standalone Docklume host. It includes album artwork, animated media expansion, scrolling titles, a seek bar, clipboard previews, native dashboard surfaces, six Island positions, and the built-in dock themes. Explorer taskbar hooking remains out of scope; all enabled features run inside Docklume. WebView2 remains the Settings UI runtime.

---

<div align="center">

[docklume.click](https://docklume.click/) · [Microsoft Store](https://apps.microsoft.com/detail/9MXSLBM2XVFP) · [Privacy](https://docklume.click/privacy/) · [hello@docklume.click](mailto:hello@docklume.click)

© 2026 Yeasin Arafat Sadiq · Free software under GPL-3.0

</div>
