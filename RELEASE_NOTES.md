Reze 1.0.2 lets your AI work with your notes from anywhere, through a small relay that you own, and fixes Undo, memory use on Linux and PDF export on Android.

## What's new

- **Your own relay.** Deploy a free Cloudflare Worker with `node agent-relay/worker/setup.mjs`, open the setup file it makes, then add your phone and computers with a QR code or pairing file. One AI link reaches all of them.
- **Sixteen AI tools over it.** With sharing on, an assistant can list and search the notes in your open folder, open and create them, read and edit tabs, see the page and its figures, and export Markdown or PDF. It never overwrites a file when creating one and stays inside the folder you opened.
- **Simpler AI settings on computers.** Choose where your AI is, then add Reze or its skill to an app in one press.
- **Your wallpaper's colours on Linux.** With Caelestia, Reze follows its palette live, in light and dark.

## Fixes

- Ctrl+Z is listed in keyboard shortcuts and can be changed, like Redo.
- Linux uses much less memory: only the font faces a note needs are loaded.
- Android: PDF export works for notes that show a picture kept beside them.

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 22.04+, Debian 11+, Fedora, AlmaLinux 9, Arch | `.deb`, `.rpm`, `.pkg.tar.zst`, `Reze-1.0.2-x86_64.AppImage`, or the one-line installer in the README |
| Windows 10 and 11, x64 | `Reze-1.0.2-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-1.0.2-macos-universal.dmg` |
| Android 8+ | `Reze-1.0.2-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

## Upgrading

- The relay is opt-in and off until you pair a device and turn sharing on. **Anyone who has your AI link can read, edit, create and export notes in the folder you share**, so keep it private.
- If you tried a relay before this release, run the setup again, update every device and pair them again.

## Known gaps

- A dragged tab is shown as a small label, not the whole window. On Wayland the desktop chooses where a new window opens.
- Footnotes have no preview in Live on computers.
- The new design is not yet checked on every screen: expect rough edges at unusual display scales and in narrow windows.
- Screen reader support has not been verified.
- macOS is ad-hoc signed and not notarized. Drag it to Applications and open it; on the warning click **Done** (not Move to Bin), then use System Settings → Privacy & Security → **Open Anyway**.
- Windows builds are not code-signed, so SmartScreen may ask you to confirm.
- Linux needs a Vulkan or GL driver.
- On Linux, Arabic is drawn unjoined and in the wrong order. Pictures of the page sent to an AI can garble Devanagari and Bengali.
