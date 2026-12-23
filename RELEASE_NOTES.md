**Beta, not a stable release.** 0.9 replaces the separate Linux (GTK), Windows (Win32) and macOS (AppKit) apps with one desktop app drawn with GPUI, on the same Rust engine. Keep a backup of notes you care about, and report problems in [Issues](https://github.com/YashMahawa/reze/issues).

## What's new

- **New desktop design.** A rail and note list down the side, two bars above the note, tabs in the window bar, grouped Settings pages and a new Export sheet.
- **Large notes open and scroll faster.** Only what is near the screen is laid out; the rest is filled in while the app is idle. Undo keeps far less in memory.
- **Themes travel as one file.** Export a theme and import it on a computer or Android phone: `.json` for colours, `.zip` when it has background pictures. Imported themes are listed in Appearance and can be renamed or removed.
- **Diagram sizing.** A labelled diagram is shown with its labels about the size of the text around it, never stretched to the column, in the apps and on paper.
- **PDF export.** One engine for every app, offline: pictures print at a readable size and are never enlarged, step decks sit side by side where they stay readable, and short tables and lead-in lines are not stranded across pages.
- **Battery.** Settings › Battery sets the frame rate while the computer is saving power.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 22.04+, Debian 11+, Fedora, AlmaLinux 9, Arch | `.deb`, `.rpm`, `.pkg.tar.zst`, `Reze-0.9.0-beta.1-x86_64.AppImage`, or the one-line installer in the README |
| Windows 10 and 11, x64 | `Reze-0.9.0-beta.1-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-0.9.0-beta.1-macos-universal.dmg` |
| Android 8+ | `Reze-0.9.0-beta.1-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

## Changes for AI agent users

- The app registers itself as `reze --live-mcp` (Settings › AI agents); `reze agent mcp`, `reze agent mcp --quick-tunnel` and `reze engine …` still work.
- The other 0.8 `reze agent` commands (headless note reading and editing under `--root`, `live`, `integrations`, `install-skill`) are no longer in the packages.

## Known gaps

- The new design is not yet checked on every screen: expect rough edges in places, above all in light theme, at unusual display scales, in narrow windows, and on Windows and macOS.
- Screen reader support in the new desktop app has not been verified.
- macOS is ad-hoc signed and not notarized (first open needs right-click, then Open).
- Windows builds are not code-signed, so SmartScreen may ask you to confirm.
- Linux needs a Vulkan or GL driver.
