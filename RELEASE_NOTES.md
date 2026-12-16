**Beta, not a stable release.** Reze is a native Markdown editor for Linux, Windows, Android and now macOS. It draws everything with each platform's own toolkit (GTK, Win32 with Direct2D, AppKit, Jetpack Compose) on one Rust engine, so it starts fast and stays light with no web engine, no Electron and no WebView. It looks and moves the same everywhere in Material 3 Expressive design: tonal surfaces, expressive shapes and motion, the same palettes (Reze red, Fuchsia, Marigold and more) and Manrope type. v0.6.34 stays the latest stable release, and nothing on the stable channel updates to this beta by itself. Keep a backup of notes you care about, and report problems in [Issues](https://github.com/YashMahawa/reze/issues).

Coming from beta.2 or beta.1? Settings and notes carry over. Coming from Super MD? Reze is the same app under a new name: notes and settings carry over on Linux and Windows; on Android, Reze installs as a new app (`dev.agichaos.reze`), so open it and choose your notes folder again.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 24.04+, Debian 13, Fedora 40+, Arch | `.deb`, `.rpm` or `.pkg.tar.zst`, or the one-line installer in the README |
| Older Linux: Ubuntu 22.04, Debian 12, Fedora 39, AlmaLinux 9, openSUSE Leap 15.6 | `Reze-0.8.0-beta.3-x86_64.AppImage`, which brings its own GTK (the installer picks it for you) |
| Windows 10 and 11, x64 | `Reze-0.8.0-beta.3-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-0.8.0-beta.3-macos-universal.dmg` |
| Android 8+ | `Reze-0.8.0-beta.3-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

Each Linux package and the AppImage were installed and started on these distributions before publishing.

## Highlights

- **One design on every platform.** Windows and macOS now draw the same dialogs, menus and Settings as Linux: the Export note sheet (PDF, Portable, Markdown, ZIP), the LaTeX repair review as cards with checkboxes, the quick switcher, the ⋮ menu with icons and shortcuts, and every Settings page, all over a blurred, dimmed page. Android follows the same wording and layout in more places.
- **Tick tasks in Read** on Linux, Windows, macOS and Android, and in Live on every platform.
- **Faster mode switches.** Switching Live and Source on Windows is 2.4–3.3× faster than in beta.2, macOS leaves Live for Read in half the time, and Android restyles far less on every caret move and scroll.
- **One unsaved-changes prompt everywhere:** Save, Don't save or Cancel.
- **AI agents on every desktop:** Settings › AI agents adds Reze to a client with Add, copies its configuration with Copy, and has a step-by-step guide; Add and Copy are greyed with a reason when the `reze` command is missing.
- **One code highlighter and one Source palette** on all four apps, so fenced code and Markdown source look the same wherever you open a note.

## Everywhere

- **YouTube cards** use the best thumbnail available, at one 16:9 size.
- **Plain quotes** are a quiet card in Read and Live, and nested quotes step in.
- **Tables** keep their natural width and use one card design.
- **Replace works in every mode;** from Read it opens Source with the replace row.
- **Icons** share one stroke weight, and Fix LaTeX is a wrench.
- **Motion:** the sidebar, mode pill, find bar and quick switcher move on one shared spring; Reduce motion turns it off.
- SVG fences whose links a chat app turned into Markdown links draw again.
- "1 note", not "1 notes"; en-US spelling ("color", "Summarize") throughout.

## macOS

- **Quick switcher** (Cmd+P) with notes and commands, and **Reopen closed tab** (Cmd+Shift+T).
- **Settings as on Linux:** grouped cards, full-width sliders and segmented rows, Interface text size (Default to Largest) that grows every control, Reduce motion, Strong focus rings, a shortcut recorder, Python as a list with a check, New note location, Storage in B/KB/MB, and Linux's About.
- **Drawn controls take the keyboard:** switches, radios, sliders and dropdowns (AppKit's pop-up buttons are gone).
- **Source and Live:** GTK's colours, line numbers at the code's size, front matter in plain ink, fenced code as one rounded card, callout formulas that fit their lines.
- **Read:** GTK's code block header (fold, line count, Copy), wide tables fade at the cut edge, SVG pictures and diagrams stay sharp when zoomed.
- **Small windows** drop Split and the zoom slider; the sidebar starts closed and slides.
- **VoiceOver** now finds every drawn control where it is drawn (the top bar, sidebar, swatches and page controls reported mirrored positions before).
- Menus stay inside the window; no interface text is smaller than 15 pt.

## Windows

- **Restores every window** of the last session; tabs drag to reorder and out into a new window, or move there from the tab menu.
- **40 editable keyboard shortcuts** as on Linux, with Ctrl+T for a new tab and Ctrl+N for a new window.
- **Reze's own text field** replaces every stock input, with a drawn right-click menu and Linux's focus ring.
- **Live:** pictures and formulas follow the editor's zoom, code sits on a rounded card, links are underlined, a callout sits on its line, and only blocks near the view are placed.
- **Editor:** a movable Split divider, link hover previews, fenced code coloured by language, inserting and replacing pictures, double-click to edit tables, and spelling that follows the note's language.
- **A note changed on disk** offers Keep mine or Reload from disk.
- The mouse wheel scrolls Live and Source again; Source uses Linux's line pitch.

## Linux

- **Windows narrow to 360 px;** the toolbar folds into More.
- **Find:** Ctrl+H opens replace from Live and Read, and the note starts below the open find bar.
- **Sidebar:** drag to widen; Contents shows the full heading on hover.
- **Fix LaTeX** is greyed with a reason when there is nothing to fix.
- Bundled JetBrains Mono; pictures stay sharp when zoomed; Read tables wrap only between words.
- Opening a web link brings the browser to the front under Hyprland.

## Android

- **Split is Source + Read,** as on the desktops, and is offered only where there is room (landscape and tablets, never a phone in portrait).
- **Small windows and split screen:** the toolbar, Export sheet and find bar fit, and the status bar stays hidden.
- **Live:** callouts show their type's icon and colour, YouTube links draw Read's card, fenced code and tables are cards, and tasks tick with a tap.
- **Read:** inline maths in a callout title is typeset; numbered tasks get a drawn box.
- Mermaid diagrams stay readable in dark mode; the palette lists only commands after `>`.

## Known gaps

- **macOS:** the DMG is ad-hoc signed and not notarized (first open needs right-click, then Open); macOS Python cells use the Python on your system.
- Tabs do not drag between Android windows, and Android decides where a new window goes.
- Sharing: Android, Windows and macOS hand the saved copy to the system's share sheet; Linux offers Open with… (the desktop's app chooser).
- Beta software: keep a backup of notes you care about.
