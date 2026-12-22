**Beta, not a stable release.** 0.9 replaces the Linux (GTK) and macOS (AppKit) apps with one app drawn with GPUI, on the same Rust engine. Keep a backup of notes you care about, and report problems in [Issues](https://github.com/YashMahawa/reze/issues).

## Downloads

| System | File |
|---|---|
| Linux: Ubuntu 22.04+, Debian 11+, Fedora, AlmaLinux 9, Arch | `.deb`, `.rpm`, `.pkg.tar.zst`, `Reze-0.9.0-beta.1-x86_64.AppImage`, or the one-line installer in the README |
| Windows 10 and 11, x64 | `Reze-0.9.0-beta.1-windows-x64-setup.exe`, or the portable `.zip` |
| macOS 11+, Apple silicon and Intel | `Reze-0.9.0-beta.1-macos-universal.dmg` |
| Android 8+ | `Reze-0.9.0-beta.1-arm64-release.apk`, or `armeabi-v7a` for older 32-bit phones |

## Changes for AI agent users

- Agents connect with `reze --live-mcp`: press **Add** again in Settings › AI agents.
- The `reze agent` and `reze engine` command-line tools are no longer in the packages.

## Known gaps

- macOS is ad-hoc signed and not notarized (first open needs right-click, then Open).
- Linux needs a Vulkan or GL driver.
