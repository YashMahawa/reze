Reze 1.0.0 replaces the separate Linux (GTK), Windows (Win32) and macOS (AppKit) apps with one desktop app drawn with GPUI, on the same Rust engine. Keep a backup of notes you care about, and report problems in [Issues](https://github.com/YashMahawa/reze/issues).

## What's new

- **New desktop design.** A rail and note list down the side, two bars above the note, tabs in the window bar, grouped Settings pages and a new Export sheet.
- **Large notes open and scroll faster.** Only what is near the screen is laid out; the rest is filled in while the app is idle. Undo keeps far less in memory.
- **Themes travel as one file.** Export a theme and import it on a computer or Android phone: `.json` for colours, `.zip` when it has background pictures. Imported themes are listed in Appearance and can be renamed or removed.
- **Diagram sizing.** A labelled diagram is shown with its labels about the size of the text around it, never stretched to the column, in the apps and on paper.
- **PDF export.** One engine for every app, offline: pictures print at a readable size and are never enlarged, step decks sit side by side where they stay readable, and short tables and lead-in lines are not stranded across pages.
- **Battery.** Settings › Battery sets the frame rate while the computer is saving power.
- **Retuned themes.** Every built-in theme has calmer paper and text for long reading, in light, dark and pure black, on computers and Android. Background patterns stay still while the note scrolls and zooms.
- **New code blocks.** A quiet Run and Copy pair in the theme's colours, output in its own card, and a header you can tap anywhere to fold.
- **Links like Obsidian.** `[[Note#Heading#Subheading]]`, `![[Note]]` embeds, and every front matter property shown.
- **Easier to read.** Larger interface text, search that also marks words in diagrams and step cards, and a fullscreen sidebar that no longer covers the page.
- **A new first note.** "The Paper Boat" shows what a note can do, with its own art, and works offline.
- **Python plots** follow the theme (or keep their own colours) and open in a viewer with zoom. On Android, output has its own card and newly installed libraries import straight away.
- **Fixes.** Diagram labels read in light themes, diagrams and answer boxes are easier to see and open, custom accent colours stay true in dark mode, phones with muted system palettes get their own hue, and PDF headings and lists have more room.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 22.04+, Debian 11+, Fedora, AlmaLinux 9, Arch | `.deb`, `.rpm`, `.pkg.tar.zst`, `Reze-1.0.0-x86_64.AppImage`, or the one-line installer in the README |
| Windows 10 and 11, x64 | `Reze-1.0.0-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-1.0.0-macos-universal.dmg` |
| Android 8+ | `Reze-1.0.0-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

## Changes for AI agent users

- The `reze agent` command line is built in: headless note reading, editing and export under `--root`, `mcp` (with 0.8's tools), `live`, `integrations`, `install-skill`, `runtime-status`, and `remove-user-install` on Linux. No Python is needed.
- On Windows the setup program puts `reze` on your PATH.

## Known gaps

- The new design is not yet checked on every screen: expect rough edges in places, at unusual display scales, in narrow windows, and on Windows and macOS.
- Screen reader support in the new desktop app has not been verified.
- macOS is ad-hoc signed and not notarized. Drag it to Applications and open it; on the warning click **Done** (not Move to Bin), then use System Settings → Privacy & Security → **Open Anyway**.
- Windows builds are not code-signed, so SmartScreen may ask you to confirm.
- Linux needs a Vulkan or GL driver.
