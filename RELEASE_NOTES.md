**Beta, not a stable release.** Reze is a native Markdown editor for Linux, Windows, Android and now macOS. It draws everything with each platform's own toolkit (GTK, Win32 with Direct2D, AppKit, Jetpack Compose) on one Rust engine, so it starts fast and stays light with no web engine, no Electron and no WebView. It looks and moves the same everywhere in Material 3 Expressive design: tonal surfaces, expressive shapes and motion, the same palettes (Reze red, Fuchsia, Marigold and more) and Manrope type. v0.6.34 stays the latest stable release, and nothing on the stable channel updates to this beta by itself. Keep a backup of notes you care about, and report problems in [Issues](https://github.com/YashMahawa/reze/issues).

Coming from beta.1? Settings and notes carry over. Coming from Super MD? Reze is the same app under a new name: notes and settings carry over on Linux and Windows; on Android, Reze installs as a new app (`dev.agichaos.reze`), so open it and choose your notes folder again.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 24.04+, Debian 13, Fedora 40+, Arch | `.deb`, `.rpm` or `.pkg.tar.zst`, or the one-line installer in the README |
| Older Linux: Ubuntu 22.04, Debian 12, Fedora 39, AlmaLinux 9, openSUSE Leap 15.6 | `Reze-0.8.0-beta.2-x86_64.AppImage`, which brings its own GTK (the installer picks it for you) |
| Windows 10 and 11, x64 | `Reze-0.8.0-beta.2-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-0.8.0-beta.2-macos-universal.dmg` |
| Android 8+ | `Reze-0.8.0-beta.2-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

Each Linux package and the AppImage were installed and started on these distributions before publishing.

## Highlights

- **macOS now has the full Reze.** The native Mac app (AppKit on the shared engine, no web view) reaches the same feature set as Linux and Windows: Live, Source, Read and Split; find and replace; spelling and grammar; several windows with tabs you can drag between them; Python cells; formulas, Mermaid and diagrams; and AI agents through the bundled `reze` command and MCP server.
- **Security hardening across the app.** Links in notes are checked against one shared allowlist, the agent tools only run trusted programs and stay inside your workspace, Android guards every file it opens, and release builds pin their tools by hash. Details are under Security; two of the changes alter behaviour you may notice (below).
- **Find and replace, foldable callouts, equation numbers, raw HTML and typewriter scrolling** now work on every platform, and notes changed by another program are noticed everywhere.
- **Task boxes are drawn as proper Material 3 boxes** on all four platforms, lined up with bullets.
- **Your phone's notes, reachable by your AI agents.** Android gets the Cloud MCP quick link the desktops have: a private link for claude.ai, ChatGPT or another computer, with no account.
- **Windows edits like Linux:** list continuation, Tab indenting, task and formatting shortcuts, the / and [[ menus, Source line numbers and folding, and each tab keeps its caret and undo.

## Changes to be aware of

- **Links in notes now open only:** web links (`http`/`https`), email (`mailto:`), links to a heading inside the same note, and notes or pictures that sit inside your notes folder or workspace. Links to PDFs and other files no longer open, and network paths (`\\server\share`) are blocked. This protects you from a shared note that tries to launch a program or open a file it should not.
- **PDF export stops with an error** when a note has blocks nested more than 64 levels deep (for example 65 `>` quote marks in a row, or lists inside lists that deep), instead of crashing.
- **New setting: Load web previews** (YouTube thumbnails). It is on by default, as before. Turn it off in Settings and Reze makes no request to YouTube; the card is drawn locally, says previews are off, and still opens the video when clicked. Available on Linux, Windows, macOS and Android.

## macOS (new in this release)

The preview DMG is universal (Apple silicon and Intel). It is ad-hoc signed and not notarized, so the first time you open it use right-click, then Open.

- **Looks and reads like Reze everywhere else:** the Material 3 header, tab pills and mode bar; Manrope at your screen's reading size with the shared heading scale and spacing; code in JetBrains Mono; the Settings palette swatches (Reze red in four tones) and the Lazy Sunday cat.
- **Drawn like Linux, not with stock controls:** frosted popover menus (Export, More, the right-click menu, / and [[), overlay scrollbars, Reze's own dialogs and progress bars, and Settings as an in-window frosted panel with Linux's switches, sliders, pills and rows, in 19 languages.
- **Live, Source, Read and Split.** Live shows formulas, tables, pictures and diagrams as Read draws them and brings Markdown back on the line you are editing. Split puts the source beside the reader, and they scroll together.
- **Everything in Read:** tables, code blocks with Run and Copy, callouts (including foldable `[!kind]-` and `[!kind]+`), numbered equations and `\ref` links, front matter as a properties card, raw HTML (alignment, image sizes, sub and superscript, `<kbd>`, `<details>`), YouTube cards, charts, trees, diagrams, Mermaid, SVG and step decks with Previous, Next and a presenter.
- **Links work in Read:** web links, links to other notes and `#heading` jumps.
- **Find and replace** in Read, Live and Source: match case, whole word, regex, close matches, match count and Replace all.
- **Spelling and grammar:** the system spell checker's suggestions plus Reze's grammar hints; Ignore and Learn work.
- **Several windows and tabs:** drag a tab between windows or out into a new one. The first window opens large and centred, and later windows open at the size you left them.
- **Sidebar and search:** your files, folder and contents, a filter, New window, and Search across notes.
- **Writing:** typewriter scrolling (View menu), pasting pictures (screenshots, copied images, or image files copied in Finder), and unsaved edits survive a crash or forced quit.
- **Notices changes by other apps:** a note changed on disk reloads, or asks you first if you have unsaved edits.
- **Python cells** with Settings › Python, as on Linux and Windows.
- **AI agents:** the `reze` command line and MCP server are inside Reze.app; Settings › AI agents sets up local clients and opens a Cloud MCP quick link, as on Linux.
- **Source:** line numbers (with the Settings switch), folding of headings and fenced blocks, and Linux's status bar. Live shows front matter in faint monospace and callouts as one rounded card.
- **VoiceOver and the keyboard:** links, `<details>`, callout folds, cell buttons and step-deck Previous and Next are reached with Tab (Control+Tab in Live) and pressed with Return or Space, with a focus ring; tasks read as checkboxes; formulas, pictures and diagrams are read by their TeX, alt text or kind; the sidebar, filter, search toggles and every Settings control are named, and the palette swatches are a radio group you move through with the arrow keys.
- Open, save and export `.reze` notes (older `.smd` notes still open), PDF, Obsidian ZIP and Reze files; open notes from Finder or at launch.

## Windows

- **Live mode** now renders blocks in place: formulas and pictures are drawn in the line, and Markdown comes back on the line the caret is on. Task items draw just their box.
- **Split view:** the two panes scroll together, clicking a block in the reader puts the source caret there, and pausing while you type no longer re-lays out the whole page.
- **Screen readers and keyboard:** links, disclosures, callout folds, code Copy and fold, and Run buttons can be reached with Tab and used with Enter or Space, with a visible focus ring. UI Automation exposes them as links, buttons and checkboxes.
- **Read:** raw HTML in notes (alignment, image sizes, sub and superscript, `<kbd>`, `<details>`), drawn Material 3 task boxes (ordered tasks put the box after the number), foldable callouts, equation numbers and `\ref` links. Folds, open `<details>` and the focus ring stay put when the page re-renders.
- **Find and replace** (Ctrl+F, Ctrl+H) with the same find card as Linux, all matches lit, and undo per tab.
- **Pictures:** paste a copied image (as Snipping Tool copies), or image files copied in Explorer, up to 24 at once, in more formats than before.
- **Drafts** survive a crash, including a second window's.
- **Fixes:** note links open again from folders reached by a long path form (`\\?\C:`); links after a rule or callout keep the accent; YouTube thumbnails now show in Read and zoomed pictures pan; tables use the shared column rule; the window opens centred above the taskbar; the real Windows toolbar menus pick their item.
- **Share** hands the saved PDF, ZIP or share copy to Windows' Share sheet (Mail, Teams, Nearby sharing).
- An installer (`setup.exe`) ships next to the portable ZIP.
- **Editing like Linux:** Markdown typing aids and paste conversion in Source too; Enter continues lists; Tab and Shift+Tab indent; Backspace removes an empty marker; Shift+Enter breaks a line inside a list; Ctrl+Enter makes or checks a task, or offers to create a missing note; shortcuts for inline code, strikethrough, maths and headings; Ctrl+Shift+V pastes plain text; LaTeX repair applies to ordinary pastes.
- **The / and [[ menus** open at the caret; [[ suggests notes and their headings as you type, and a link to a heading jumps there.
- **Source:** line numbers, folding of headings and fenced blocks, and Linux's status bar.
- **Tabs keep their caret and undo history**, every edited note autosaves even after you switch tabs, undoing back to the saved text clears the unsaved mark, and discarded edits stay discarded after a restart. Ctrl+Shift+T reopens a closed tab.
- **Find:** ignoring case folds Unicode (STRASSE finds Straße), patterns and replacements of any length, a new search starts from the page you are reading, and Search across notes includes unsaved edits and selects the exact result.
- **Drawn like Linux:** the sidebar drawer with Your files and Folder/Contents, frosted menus, Settings and PDF options as rounded sheets over the blurred page, and overlay scrollbars in every list; Settings › AI agents is Linux's page, with the Cloud MCP quick link.

## Linux

- **Wider support:** runs on Ubuntu 24.04 and newer with the system GTK, and older distributions through the AppImage, which now carries its own GTK. Web previews and update checks go over HTTPS inside Reze (no `curl`).
- **Find and replace** (Ctrl+F, Ctrl+H), foldable callouts, equation numbers and `\ref` links, raw HTML in notes.
- **Changed on disk:** a note edited by another program reloads, or asks first when you have unsaved edits, with a banner, a badge on the tab and a scrollable tab strip.
- **Typewriter scrolling** now works in Live as well as Source.
- **Live and Source:** a click shows its line at once, undo and redo change only what they touch, fenced code is coloured as in Read, and Source hangs wrapped list and quote lines and folds long fences.
- **PDF export** carries every picture, and Save As keeps pictures bundled in the note.
- Resize edges on floating desktops, and window buttons that follow the desktop.
- **Step decks:** every step keeps the card's height; a picture fits its step even when the step was hidden while it loaded; two-finger swipes move the slide with your fingers and snap or spring back; arrow keys and swipes go to the deck under the pointer; no focus ring after a click.
- **Live:** only the inline formula, picture or link you are on shows its Markdown; Shift-click edits a picture. Find starts from what is on screen and is quicker in long notes. Python environments in your project are found without starting them.
- Fixed an edit in Source wiping the note on the way back to Live.
- Fixed the AppImage not recognising some pictures.
- **Contents** in the sidebar folds by section with chevrons and guide lines, as on Android.
- **Share** a note to mail, chat or cloud apps: after the share copy is saved, Open with… offers the system's app chooser.
- Zooming with the lock on stays centred; wheel and pinch zoom settle on 100 % near it; the Share dialog's PDF tab no longer leaves a bright band.

## Android

- **Cloud MCP quick link:** Settings › Agent connection › Quick link gives claude.ai, ChatGPT or another computer's agents a private link to the notes open on your phone, with no account and no Reze server. Cloudflare's tunnel tool (about 30 MB) downloads into Reze on first use and is checked against a pinned SHA-256; the link ends when you press Stop or close Reze.
- **Split** on landscape phones, and a docked sidebar on tablets.
- **Faster editors:** typing and scrolling on long notes are smoother; Source has line numbers and folding; Live uses its real font weights.
- **Read keeps Linux's rhythm:** spacing between headings, paragraphs, lists, callouts, tables and the properties card now matches the desktop.
- **Live** draws charts, trees and diagrams, callouts as one card and table headers as on Linux; a linked picture follows its link.
- **32-bit ARM phones are supported.** Each release now has two APKs: `arm64` for 64-bit phones (Python 3.13) and `armeabi-v7a` for older 32-bit ARM phones (Python 3.11, the newest available for them). Both have every feature, and the in-app updater downloads the right one for your phone.
- **Find** gains match case, whole word, regex and Replace all; closing the bar leaves a caret instead of a tinted selection.
- **Read:** raw HTML, drawn Material 3 task boxes, foldable callouts, equation numbers and `\ref` links; Read and Live use your reading font, and Read honours reading width.
- **Tables** use the shared column rule and long code breaks; Live adds double-tap to edit, and Back ends editing. Tall inline maths no longer overlaps, and zoom and wide equations are quieter.
- **Undo and redo** replay exactly (undoing a deleted bracket no longer re-pairs it), smart edits are a single step, and history survives a font, density or language change.
- **Typewriter scrolling** and grammar hints; writing settings apply at once. Spell check added.
- **Conflicts:** a note changed elsewhere never replaces your edits silently. There is a notice you can hide, a badge on the tab, and Ctrl+Z.
- **Python:** a running cell can be stopped; package installs from the index are checked against pinned digests, and a failed Install says why. Offline now reads "couldn't be reached" instead of "isn't available for Android".
- Notes lent by other apps are kept as a copy, portable notes save as `.reze`, and Live and Source style a note as soon as it opens.
- Reze red appears as a four-tone palette swatch, with the Lazy Sunday meow; Source scrolls more steadily.

## Everywhere

- **Web pictures** (`![](https://…)`) show in Read and Live, are cached, and go into PDF exports; a "Show web images" setting turns them off.
- **Report a bug** from About on the desktops and the menu on Android.
- **A YouTube link alone on its line shows as the video's card** in Read and Live, as on Android: `youtu.be` links (with `?si=`), watch, Shorts and live links. A link in a sentence, or with its own text, stays a link.
- **Larger interface text:** no label, caption or hint is smaller than 15 px on Linux, Windows or macOS.
- **The sidebar button** stays where it is and changes its icon with a short animation (an outlined panel when the sidebar is closed, a filled one when it is open) instead of turning red.
- **Auto-pairing is smarter:** `**`, `__`, `~~`, `==`, `$$` and fences grow as balanced pairs, and Backspace removes an empty pair in one go (Linux, Windows, Android).
- **Equations number themselves as in LaTeX** in Read and PDF unless they carry `\tag`, `\notag` or `\nonumber`; starred environments (`equation*`, `align*`) now typeset, as do `multline` and `flalign`.
- **Task lists** show a single box in the bullet's place, drawn as a Material 3 box and centred on the text.
- **`.reze` is the portable note format everywhere.** New portable notes are saved as `.reze`; `.smd` and `.fmd` notes still open. Agents and the MCP server call the format `reze` (`smd` still works), and Linux registers its own file type for `.reze` notes.
- Raw HTML in notes renders as on GitHub in Read.
- The old web app and the Qt desktop app are gone from the source; the native apps replace them.

## Security

- **One link policy on every platform.** Only web links, email, in-note anchors and notes or pictures inside your folder or workspace open. Links can no longer launch programs or open arbitrary files, and a network path can no longer make Windows send your credentials to another computer when you hover over a link. Embedded HTML in notes follows the same rule for links and pictures.
- **Agent access.** The agent tools run only the real Reze engine (owned by you, not writable by others), stay inside the roots you gave them (live tabs outside them are not listed or touched), write only note files, and refuse hidden folders, symlinks and outside pictures in screenshots and exports. Agent edits never make a file executable. Credentials end when the link ends, and are kept away from Python cells and helper programs.
- **Cloud relay.** A bad connection upgrade no longer stops it; unused enrolments expire after ten minutes; revoking a device cancels its export links and, for the last device, removes the workspace and its connector URL; each workspace has limits so one cannot starve another; dependencies are updated. Choosing a different workspace on Windows ends the cloud tunnel for the old one.
- **Python.** Listing environments in Settings never runs a program found inside a notes folder, and a note folder's modules cannot shadow Reze's own while a cell starts.
- **Android.** Every file the app opens (pictures, pastes, drops, fonts, exports, saves) is checked against the app's private storage, so a crafted link cannot read Reze's own files into a note or overwrite them. Python wheels are checked against pinned SHA-256 digests, with safe extraction.
- **SVG pictures are made inert.** Scripts, event handlers, embedded web content and links or styles that fetch from the internet are removed from SVGs that Reze saves or exports (desktop exports, and every SVG Android stores: picked, pasted, sent by an agent or inside an opened note). Safe SVGs are kept byte for byte.
- **Engine.** Nested blocks, step decks and equation tags are bounded so a crafted note cannot crash export (see the PDF note above), and a prefixed SVG root no longer breaks.
- **Build.** The tool that packages the Windows and macOS agent is pinned with hashes.

## Fixes

- Wide equations, tall inline maths and links no longer overlap or sit under neighbouring text (underlines now fall below descenders).
- Windows `\ref` jumps settle on the equation; in-note links work.
- Tables: cells centre in their row, columns keep whole words, and a table too wide shrinks its text with its columns.
- Task and bullet text now share one column, and wrapped lines meet the first line's text.

## Known gaps

- **macOS** quotes do not yet have the side bar in Read; the DMG is ad-hoc signed and not notarized (first open needs right-click, then Open); macOS Python cells use the Python on your system.
- **Read mode cannot tick tasks** on any desktop. Tick them in Live or Source.
- Windows keeps your unsaved edits and warns once when a note changes on disk, instead of asking to keep or reload.
- Tabs do not drag between Android windows, and Android decides where a new window goes.
- Sharing: Android, Windows and macOS hand the saved copy to the system's share sheet; Linux offers Open with… (the desktop's app chooser).
- Beta software: keep a backup of notes you care about.
