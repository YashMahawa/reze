**Beta, not a stable release.** The second beta of 0.8 is the first Reze release with all four native apps: Linux, Windows, Android and, new here, **macOS**. v0.6.34 stays the latest stable release, and nothing on the stable channel updates to this beta by itself. Keep a backup of notes you care about, and please report problems in [Issues](https://github.com/YashMahawa/reze/issues) or from **Report a bug** (About on the desktops, the menu on Android).

## Downloads

| Platform | File |
|---|---|
| Linux (Ubuntu 24.04+, Debian 13, Fedora 40+, Arch) | `.deb`, `.rpm` or `.pkg.tar.zst`, or the one-line installer in the README |
| Older Linux (Ubuntu 22.04, Debian 12, Fedora 39, AlmaLinux 9, openSUSE Leap 15.6) | `Reze-0.8.0-beta.2-x86_64.AppImage` (bundles its own GTK; the installer picks it for you) |
| Windows 10/11 x64 | `Reze-0.8.0-beta.2-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+ (Apple silicon and Intel) | `Reze-0.8.0-beta.2-macos-universal.dmg`: not notarized yet, so open it the first time with right-click → Open |
| Android 8+ | `Reze-0.8.0-beta.2-arm64-release.apk`, or `-armeabi-v7a-` for older 32-bit phones |

Every package was installed and started on each listed Linux distribution in CI before publishing.

## What's new since 0.8.0 beta 1

### macOS (new)
A native AppKit app on the same Rust engine, drawn in Reze's Material 3 Expressive design rather than stock controls:
- **Read, Live, Source and Split**, with typeset maths, numbered equations, callouts, tables that fit or scroll sideways, charts, trees, diagrams, Python cells, step decks, YouTube cards and raw HTML.
- **Tabs and windows:** several windows, tabs that drag between them, the sidebar with Your files, Folder and Contents, Search across notes, and Find and Replace (formulas found by their TeX).
- **Writing:** auto-pairing, smart paste (links, YouTube, rich text, LaTeX repair), the / insert and [[ link menus, spelling and grammar checks, typewriter scrolling, Source line numbers and folding.
- **Settings as on Linux:** Appearance (palettes, custom colour and themes), Reading, Writing, Python, AI agents (local MCP and a Cloud MCP quick link), Accessibility, Language (19 languages), Updates and About.
- **Safe with your notes:** drafts survive a crash or forced quit, and notes changed by another app reload or ask first.
- **VoiceOver** reads and presses the drawn controls.

### Android
- **Cloud MCP quick link:** Settings › Agent connection › Quick link gives claude.ai, ChatGPT or another computer's agents a private link to the notes open on your phone, with no account. Cloudflare's tunnel tool (about 30 MB) downloads into Reze on first use and is checked against a pinned SHA-256.
- **Split** on landscape phones, a docked sidebar on tablets.
- **Find and Replace:** match case, whole word, regular expressions, Replace all.
- **Faster editors:** smoother typing and scrolling on long notes; Source line numbers and folding; Live in its real weights.
- **Read spacing as on Linux:** headings, lists, callouts, tables and the properties card keep the desktop's rhythm.
- **Live:** charts, callout cards and tables as Read draws them; a linked picture follows its link.
- Undo and redo replay exactly and survive rotation; conflicts never replace your edits silently.
- Web images, equation numbers and `\ref` links, typewriter scrolling, grammar hints, and a 32-bit ARM APK for older phones.

### Windows
- **Editing like Linux:** Markdown typing aids and paste conversion in Source; Enter continues lists; Tab and Shift+Tab indent; Backspace removes an empty marker; Ctrl+Enter makes or checks a task; formatting shortcuts for code, strikethrough, maths and headings; the / and [[ menus with notes and headings.
- **Source:** line numbers, folding of headings and fenced blocks, and Linux's status bar.
- **Live** renders formulas, pictures and blocks in place and shows Markdown only on the caret's line.
- **Find:** Unicode case folding (STRASSE finds Straße), patterns of any length, a new search starts from the page you're reading, and searching across notes includes unsaved edits.
- **Tabs keep their caret and undo history**, and each note autosaves even after you switch tabs; Ctrl+Shift+T reopens a closed tab.
- **Linux's drawn interface everywhere:** the sidebar drawer, frosted menus, Settings and PDF options as sheets, overlay scrollbars; no stock Windows controls left.
- Screen readers reach the drawn controls (UI Automation); an installer ships next to the portable ZIP.

### Linux
- **Runs on more systems:** Ubuntu 24.04 and newer with the system's GTK, and older distributions through an AppImage that bundles GTK.
- Live and Source restyle only what an edit changes; Find is much faster on long notes; Live shows a clicked line at once.
- A conflict banner and tab badge when a note changes on disk; PDF export carries every picture.
- Find finds formulas by their TeX; step decks swipe with your fingers; folds, footnotes and heading links behave as in Read.

### Everywhere
- **Material 3 task boxes** in Read instead of font glyphs; raw HTML (alignment, sub/sup, kbd, sized images, details) renders on every platform.
- **Agents stay inside your folders:** the MCP server, CLI and relay are confined to the roots you choose, run only Reze's own engine, and never pass your link's credentials on.
- Equations number themselves as in LaTeX, starred environments included.
- Portable notes are `.reze` everywhere (`.smd` still opens).
