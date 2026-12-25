Reze 1.0.1 redesigns step cards, adds a formatting toolbar, and fixes what 1.0.0 got wrong around charts, copying, pasting and long code.

## What's new

- **Redesigned step cards.** One card size per deck that stays put between steps and while zooming, the diagram beside the words when there is room, clearer contrast, and a new fullscreen layout.
- **A formatting toolbar.** A floating bar while you edit on computers (the **A** button beside Save shows or hides it), and a bar with a tools panel on Android.
- **Code blocks start closed.** Open the ones you need; they stay as you left them.
- **Pictures match diagrams.** PNG, JPEG and GIF pictures sit in the same rounded box and open in the viewer.
- **`==Highlights==` are drawn.**
- **Keyboard shortcuts** can be searched, and on macOS tabs switch as they do in Chrome (⌥⌘←/→, ⌃Tab, ⌘1–9).
- **Fullscreen** has its own Settings button.
- **Drag tabs between windows.** The dragged tab stays visible outside the window; drop it to open a new window or onto another window's tab bar.
- **Better link previews.** Section links and footnotes show their text, and previews stay current and fit narrow windows.
- **A new `reze` skill for AI agents,** including animated GIFs. Install it with `npx skills add https://github.com/YashMahawa/reze`, or in Claude Code with `/plugin marketplace add YashMahawa/reze` and `/plugin install reze@reze`.

## Fixes

- Chart sliders work on computers.
- A very large embedded picture or line no longer freezes the app, and pictures pasted into an unsaved note are kept as files.
- Copy puts a real image on the clipboard on Windows; diagrams offer PNG, SVG and source, and copied SVG pastes back as a picture.
- Centre lock keeps a zoomed page centred, and touchpad zoom is steadier.
- Long code lines stay in their box, and themes reach every button.
- Linux windows without server decorations can be resized from their edges.
- Android: the keyboard comes up from the tools panel before the first tap, Source view indentation, landscape step cards, Live diagram boxes, finding copied LaTeX, search highlighting inside maths and tables, and pasting pictures.
- The command line and MCP server: save-as, live titles, export paths and clearer errors.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 22.04+, Debian 11+, Fedora, AlmaLinux 9, Arch | `.deb`, `.rpm`, `.pkg.tar.zst`, `Reze-1.0.1-x86_64.AppImage`, or the one-line installer in the README |
| Windows 10 and 11, x64 | `Reze-1.0.1-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-1.0.1-macos-universal.dmg` |
| Android 8+ | `Reze-1.0.1-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

## Upgrading

- The last Super MD names are gone. Older `.smd`, `.fmd` and theme files still open. Reze 1.0.0 may not read notes or themes written with the new names.
- AI agent users: reconnect from **Settings → Agents** if your client still lists a `super-md` server. `reze agent install-skill --replace` updates an older skill.
- If you host your own agent relay, update it together with the apps.
- Android may ask you to choose Reze again as the default app for notes.

## Known gaps

- A dragged tab is shown as a small label, not the whole window. On Wayland the desktop chooses where a new window opens.
- Footnotes have no preview in Live on computers.
- The new design is not yet checked on every screen: expect rough edges at unusual display scales and in narrow windows.
- Screen reader support has not been verified.
- macOS is ad-hoc signed and not notarized. Drag it to Applications and open it; on the warning click **Done** (not Move to Bin), then use System Settings → Privacy & Security → **Open Anyway**.
- Windows builds are not code-signed, so SmartScreen may ask you to confirm.
- Linux needs a Vulkan or GL driver.
