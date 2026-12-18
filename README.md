<p align="center">
  <img src="docs/assets/reze-logo.svg" width="112" height="112" alt="Reze logo">
</p>

<h1 align="center">Reze</h1>

<p align="center">
  Beautiful, fast native Markdown notes for LaTeX, diagrams and step-by-step explanations.<br>
  Material 3 Expressive design on every system, no web engine underneath. Free and open source.<br>
  <sub>Reze was previously named Super MD.</sub>
</p>

<p align="center">
  <a href="https://reze.vexlor.dev">Website</a> ·
  <a href="#install">Install</a> ·
  <a href="#benchmarks-vs-obsidian">Benchmarks</a> ·
  <a href="docs/AUTHORING.md">Authoring guide</a> ·
  <a href="#build-and-contribute">Build from source</a> ·
  <a href="LICENSE">MIT License</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/read-dark.webp">
  <img src="docs/assets/readme/read-light.webp" width="100%" alt="Reze for Linux showing a Fourier series note with a callout, typeset equations and a contents outline">
</picture>

Reze opens ordinary Markdown files and folders and renders the maths,
tables, diagrams and images in them natively. Two things set it apart:

- **It looks good.** One Material 3 Expressive design on Linux, Windows,
  Android and macOS: rounded, tonal surfaces, expressive shapes and motion,
  typeset maths and your choice of colour or a whole palette.
- **It is fast, with no web engine.** Each system gets a real native app
  (GTK4 on Linux, Win32 with Direct2D on Windows, Jetpack Compose on
  Android, AppKit on macOS) on one Rust engine, so it starts quickly and stays
  light: a native alternative to Electron note apps such as Obsidian.

No vault, import step, account or note database: write in `.md`, carry a note
and its images in one portable `.reze` file to share, and export a typeset PDF
offline.

## Benchmarks vs Obsidian

With the same 241 KB maths note open, Reze for Linux uses **73 MB** of memory
against Obsidian's **462 MB**. It draws the note in **0.65 s** against **1.38 s**,
and uses **8.7 %** of a core while scrolling against **50.6 %**. Idle, it wakes
about once every two seconds; Obsidian wakes about 26 times a second.

| Large note (241 KB), median of 5 runs | Reze | Obsidian 1.15.1 |
|---|---:|---:|
| Memory, PSS over every process | 73 MB | 462 MB |
| Launch until the note is fully drawn | 0.65 s | 1.38 s |
| Launch until first paint | 0.58 s | 0.80 s |
| CPU while scrolling (one core = 100 %) | 8.7 % | 50.6 % |
| CPU while idle | 0.0 % | 1.2 % |
| Wakeups per second while idle | 0.5 | 25.7 |

Measured on an Intel Core i3-1315U with 16 GB of RAM, running Arch Linux on a
headless Wayland desktop. Reze was built from commit `adf2b986`. Both apps
ran full-screen at 1920×1080 with the same note, Reze in Read mode and
Obsidian in Reading view, each with a fresh profile. Obsidian won only on the
small note's scroll CPU, where neither app had anything to scroll. Scrolling is
measured as CPU use, not frame rate.

The small and medium notes, the script, every raw run and the known limits are
in [`benchmarks/`](benchmarks/README.md). The script can run on your own machine.

## Why it's different

- **Material 3 Expressive, everywhere.** The same considered design on every
  system, in light and dark, with Reze red or multicolour palettes such as
  Fuchsia and Marigold that tint the paper, ink and background together.
- **Native, not a web page in a window.** The Linux app draws text, LaTeX,
  tables and SVG with GTK4 and Rust. Android uses Jetpack Compose. Fewer
  processes, a fraction of the memory and smooth scrolling on modest laptops.
- **Built for studying.** Step cards turn a derivation into slides; callouts,
  outlines and a focus-friendly reader keep long notes navigable.
- **Maths stays typeset while you write.** Live mode shows the LaTeX source
  only for the line under the caret; Source, Read and Split are one click away.
- **An AI agent that works in the note you have open.** Over MCP, Claude,
  ChatGPT, Codex, Cursor or Gemini CLI read the open tab and write edits into
  it, live, as one undo step.
- **Your files stay files.** Plain `.md` in any folder, a portable `.reze`
  that unpacks back to `.md` and images in one step (older `.smd` files still
  open), Obsidian-compatible export, and offline PDF through a built-in Typst
  engine.

### Step cards

<img src="docs/assets/readme/step-card.webp" width="100%" alt="A step card in Reze showing step 3 of 5, an animated GIF of square-wave partial sums">

A ```` ```reze-steps ```` block becomes a deck you move through with the arrow
keys. Each step can hold maths, an image or GIF, code, a table or a Mermaid
diagram. See the [showcase note](docs/assets/showcase/fourier-series.md).

### Live, Source, Read and Split

<img src="docs/assets/readme/modes.gif" width="100%" alt="Switching between Live, Source, Split and Read on a Fourier series note: Live shows the LaTeX under the caret, Source shows Markdown, Split shows both, Read is fully typeset">

### Live mode

<img src="docs/assets/readme/live-mode.webp" width="100%" alt="Live mode: the equation under the caret shows its LaTeX source while the rest of the note stays typeset">

### An agent that edits the open note

<img src="docs/assets/readme/agent-edit.webp" width="100%" alt="A callout explaining why every a_k is zero for the square wave, inserted by an AI agent under the coefficients table">

The callout above was written into the open note by an agent through Super
MD's MCP server. The app checks the note's revision before applying an edit,
so it never overwrites what you are typing, and merges the change as one undo
step without reloading. The agent sees the open tabs and their full text,
including unsaved edits, and can ask for a picture of the note as it is on your
screen. On Android and in the 0.6 desktop app it also sees your selection.

Local agents connect over loopback MCP, and Settings → AI agents adds Reze
to Claude Code, Claude Desktop, Codex, Cursor and Gemini CLI. For claude.ai or
ChatGPT on the web, **Get a link** opens a free Cloudflare quick tunnel with a
private token; no account is needed. Agent access is off until you turn it on.

## Install

### Linux

```sh
curl -fsSL https://yashmahawa.github.io/reze/install.sh | sh
```

The installer adds the signed package repository for your distribution, or
installs an AppImage in `~/.local` elsewhere. Uninstall with
`curl -fsSL https://yashmahawa.github.io/reze/install.sh | sh -s -- --uninstall`.

The native Linux app ([0.8.0 beta.3](https://github.com/YashMahawa/reze/releases/tag/v0.8.0-beta.3), x86-64)
comes as packages that use the system's GTK 4.14 or newer: Ubuntu 24.04,
Debian 13, Fedora 40, Arch, or newer. On older systems the installer picks the
AppImage instead, which carries its own GTK and runs on Ubuntu 22.04, Debian 12,
Fedora 39, AlmaLinux 9, openSUSE Leap 15.6 and newer.

The manual steps below do what the installer does. Each first downloads the
repository key and checks it: go on only if the second command prints
`7F2F4DE0749FCB6CF258F571E10363086D934BF4`.

```sh
curl -fsSLo reze.asc https://yashmahawa.github.io/reze/reze.asc
gpg --show-keys --with-colons reze.asc | awk -F: '/^fpr/ { print $10; exit }'
```

<details>
<summary>Debian and Ubuntu (apt)</summary>

```sh
gpg --dearmor < reze.asc | sudo install -Dm644 /dev/stdin /usr/share/keyrings/reze-archive-keyring.gpg
printf 'Types: deb\nURIs: https://yashmahawa.github.io/reze/apt\nSuites: stable\nComponents: main\nArchitectures: amd64\nSigned-By: /usr/share/keyrings/reze-archive-keyring.gpg\n' | sudo tee /etc/apt/sources.list.d/reze.sources
sudo apt update && sudo apt install reze
```

</details>

<details>
<summary>Fedora (dnf)</summary>

```sh
sudo install -Dm644 reze.asc /etc/pki/rpm-gpg/RPM-GPG-KEY-reze
printf '[reze]\nname=Reze\nbaseurl=https://yashmahawa.github.io/reze/rpm/fedora/x86_64\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=1\ngpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-reze\nmetadata_expire=6h\n' | sudo tee /etc/yum.repos.d/reze.repo
sudo dnf install reze
```

</details>

<details>
<summary>Arch Linux (pacman)</summary>

```sh
sudo pacman-key --add reze.asc
sudo pacman-key --lsign-key 7F2F4DE0749FCB6CF258F571E10363086D934BF4
printf '\n[reze]\nSigLevel = Required\nServer = https://yashmahawa.github.io/reze/arch/$arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu reze
```

</details>

Packages and repositories are signed with key
`7F2F 4DE0 749F CB6C F258 F571 E103 6308 6D93 4BF4`. More detail, including the
AppImage and tarball, is in [packaging/linux](packaging/linux/README.md).

<details>
<summary>Moving from Super MD</summary>

Reze was called Super MD, and its package repositories moved with the GitHub
rename from `yashmahawa.github.io/super-md` (which no longer resolves) to
`yashmahawa.github.io/reze`. Until 0.7.0 beta.4 the packages keep their
`super-md` names: only the repository address changes. Switch it with the
command for your distribution, then update as usual.

```sh
# Debian and Ubuntu
sudo sed -i 's#github.io/super-md/#github.io/reze/#' /etc/apt/sources.list.d/super-md.sources
sudo apt update && sudo apt install super-md

# Fedora
sudo sed -i 's#github.io/super-md/#github.io/reze/#g' /etc/yum.repos.d/super-md.repo
sudo dnf upgrade --refresh super-md

# Arch Linux
sudo sed -i 's#github.io/super-md/#github.io/reze/#' /etc/pacman.conf
sudo pacman -Syu super-md
```

Or run the one-line installer again; it updates the address for you. From
beta.4 the package is called `reze` and replaces `super-md` on its own
(`apt install reze`, `dnf install reze` or `pacman -S reze` after the
installer switches the repository entry). Your notes, settings and agent
setup carry over: Reze moves `~/.config/super-md` and `~/.local/share/super-md`
to `…/reze` on its first start and leaves a link under the old name, and the
`super-md` command keeps working as an alias for one release. On Android,
Reze installs as a new app; see the release notes.

</details>

### Android

Download
[`Reze-0.8.0-beta.3-arm64-release.apk`](https://github.com/YashMahawa/reze/releases/tag/v0.8.0-beta.3)
for most phones (Android 8 or newer, ARM64), or
`Reze-0.8.0-beta.3-armeabi-v7a-release.apk` from the same release for older
32-bit ARM phones.

<img src="docs/assets/readme/android-reading.webp" width="240" alt="Reze on Android: Read mode in the Reze red palette, with a callout, a display equation and a chart"> <img src="docs/assets/readme/android-reading-dark.webp" width="240" alt="Reze on Android: Read mode in dark Marigold, with a callout, a display equation and a table">

### Windows

Download
[`Reze-0.8.0-beta.3-windows-x64.zip`](https://github.com/YashMahawa/reze/releases/tag/v0.8.0-beta.3),
unzip it anywhere and run `Reze.exe`, or use the installer
`Reze-<version>-windows-x64-setup.exe` from the same release. Windows 10 or 11, x64. The app is
native (Win32 with Direct2D and DirectWrite on the same Rust engine as Linux)
and is not code-signed yet, so SmartScreen may ask you to confirm.

### macOS

Download
[`Reze-0.8.0-beta.3-macos-universal.dmg`](https://github.com/YashMahawa/reze/releases/tag/v0.8.0-beta.3),
one native app (AppKit, on the same Rust engine) for Apple silicon and Intel,
macOS 11 or newer. Drag Reze to Applications. It is not notarized yet, so open
it the first time with right-click → Open. The Mac app is new in 0.8.0 beta 2:
please report anything that looks or works differently from Linux.

The last Qt build, **0.6.34**, stays on the
[0.6.34 release](https://github.com/YashMahawa/reze/releases/tag/v0.6.34).

Release checksums are in `SHA256SUMS` on each release. For update behaviour,
see [updates](docs/UPDATES.md).

## Platform status

| Platform | Interface | Version | Status |
|---|---|---|---|
| Linux x86-64 | GTK4 + Rust, Material 3 Expressive | 0.8.0 beta | Public beta |
| Android 8+ ARM64 | Kotlin + Jetpack Compose | 0.8.0 beta | Public beta |
| Windows 10/11 x64 | Win32 + Direct2D/DirectWrite + Rust | 0.8.0 beta | Public beta |
| macOS 11+ (Apple silicon, Intel) | AppKit + Rust | 0.8.0 beta | Early public beta |

The interface is available in 20 languages.

## PDF export

<img src="docs/assets/readme/pdf-page.webp" width="320" align="right" alt="An exported PDF page of the Fourier series note with typeset equations and a table">

Export builds the PDF with a built-in Typst engine, offline: vector maths and
diagrams, tables that break across pages, and controls for page size, margins,
fonts and spacing. No browser print dialog.

```sh
super-md engine export notes.md notes.pdf
```

<br clear="right">

## Design: Material 3 Expressive

Reze is designed, not just themed. Every app follows Material 3 Expressive:
tonal surfaces instead of hard borders, rounded and expressive shapes, a
readable type scale with Manrope for prose and real TeX for maths, and motion
that settles rather than snaps. Windows, Linux, Android and macOS share the
same layout, icons and colour system, with small touches for each platform.
Themes can change the whole workspace, not just an accent colour: separate
reader, sidebar and toolbar artwork, coordinated light and dark palettes, and
independent styles for code, output, tables and callouts.

<img src="docs/assets/readme/settings-appearance.webp" width="100%" alt="Settings, Appearance with the Fuchsia palette chosen: workspace and fullscreen themes and the theme colour swatches">

Theme colour starts on Reze red, a Material 3 palette like Android's (a main
colour, a partner for tabs and selection, a third for highlights). Multicolour
palettes such as Fuchsia and Marigold tint the paper and ink apart with a quiet
background pattern, and Lazy Sunday is for cat people.

<table>
  <tr>
    <td width="33%"><strong>Fuchsia</strong> · light</td>
    <td width="33%"><strong>Marigold</strong> · dark</td>
    <td width="33%"><strong>Lazy Sunday</strong> · light</td>
  </tr>
  <tr>
    <td><img src="docs/assets/readme/palette-fuchsia-light.webp" width="100%" alt="The Fuchsia palette in light mode: pink paper with fine diagonal lines"></td>
    <td><img src="docs/assets/readme/palette-marigold-dark.webp" width="100%" alt="The Marigold palette in dark mode: deep brown paper with orange accents and a faint grid"></td>
    <td><img src="docs/assets/readme/palette-lazy-sunday-light.webp" width="100%" alt="The Lazy Sunday palette: sleepy cats drawn behind the note"></td>
  </tr>
</table>

Custom themes go further: separate reader, sidebar and toolbar artwork and
styles for code, tables and callouts; see
[artwork credits](docs/media/themes/ARTWORK.md). Start from
[Lazy Sunday cats](public/themes/lazy-sunday-cats.supermd-theme.json), or give
the [theme authoring guide](docs/THEMING.md) to an AI.

## AI agents: CLI, MCP and authoring skill

The installation includes the CLI and MCP server; a separate Python install is
unnecessary. Linux uses `super-md`, Windows uses `super-md-cli.exe` in the
installation directory, and macOS uses
`/Applications/Reze.app/Contents/MacOS/super-md`.

Publish the MCP server for claude.ai or ChatGPT on a free Cloudflare quick
tunnel (or press **Get a link** in Settings → AI agents):

```sh
super-md agent mcp --quick-tunnel
```

Without `--root` the server shares the notes open in Reze; turn on Live Agent
Access in Settings → AI agents first. Add `--root DIR` to serve a folder on disk
instead.

Install the bundled study-note skill for your agent:

```sh
super-md agent install-skill                  # Codex (default)
super-md agent install-skill --agent claude
super-md agent install-skill --agent cursor
```

Pass `--agent` (`codex`, `claude`, `cursor`, `gemini` or `agents`) or
`--destination PATH`. `--replace` backs up an existing skill and keeps its local
preferences.

Create and inspect notes without opening the app:

```sh
mkdir -p ./course && printf '# Draft\n' > ./course/draft.md
super-md agent --root ./course create notes.md --content-file draft.md
super-md agent --root ./course read notes.md
```

Paths after `--root` are relative to that root (or absolute paths inside it).

Register the stdio server with Codex, or with any client that reads JSON MCP
configuration:

```sh
codex mcp add super-md -- super-md agent mcp --root /absolute/path/to/course --transport stdio
```

```json
{"mcpServers":{"super-md":{"command":"super-md","args":["agent","mcp","--root","/absolute/path/to/course","--transport","stdio"]}}}
```

`super-md agent --root DIR call TOOL --arguments-json '{...}'` invokes the same
named MCP tools from the shell. See [the full agent interface](docs/AGENT-INTERFACE.md)
and the [skill installation guide](docs/skills/INSTALL.md).

<details>
<summary>Install only the Linux CLI</summary>

```sh
curl -fsSL https://raw.githubusercontent.com/YashMahawa/reze/main/scripts/install-cli.py | python3
```

Installs or updates the executable in `~/.local/bin` with checksum
verification and a backup of the previous binary. Supports `--dry-run` and
`--prefix` when run as a script.

</details>

## Build and contribute

Every Reze app is native; there is no web engine. The repository holds the
Linux app (`desktop/linux-gtk`, Rust and GTK4), the Windows app
(`desktop/windows-native`, Rust and Win32), the Android app (`android/`, Kotlin
and Compose) and the shared Rust core and PDF engine (`smd-core/`). The Python
in `desktop/` is the agent CLI and MCP server, and `agent-relay/` (TypeScript)
is the small relay server for agent connections. Start with the [development guide](docs/DEVELOPMENT.md), the
[note format](FORMAT.md) and the [authoring reference](docs/AUTHORING.md).
Changes to rendering should be checked on Linux and Android; changes to PDF
preparation should also cover the engine.

<details>
<summary>Linux app quick start</summary>

Rust stable and the GTK 4.14 and Pango 1.50 (or newer) development packages are required.

```sh
cargo run --release --manifest-path desktop/linux-gtk/Cargo.toml
```

</details>

<details>
<summary>Useful shortcuts</summary>

Use Ctrl on Linux and Windows and Command on macOS.

| Shortcut | Action |
|---|---|
| Ctrl/Command+T | New tab |
| Ctrl/Command+W | Close tab |
| Ctrl/Command+Shift+T | Reopen closed tab |
| Ctrl/Command+Tab | Next tab |
| Ctrl/Command+O / S | Open / Save |
| Ctrl/Command+F | Find; Source also supports replace |
| Ctrl/Command+Z / Y (Shift+Z on macOS) | Undo / Redo |
| Ctrl/Command++ / − / 0 | Content zoom / reset |
| Ctrl/Command+N or Shift+N | New window |
| F11 / Escape | Enter / leave fullscreen |
| ← / → over a step card | Previous / next step |

</details>

Bug reports and pull requests are welcome on
[GitHub issues](https://github.com/YashMahawa/reze/issues).

## License

Reze's original code is available under the [MIT License](LICENSE).
Bundled libraries, fonts and icons keep their own licences and notices. See
[desktop distribution notices](desktop/NOTICE.md) and
[third-party UI licences](public/third-party-ui-licenses.txt).
