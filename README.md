<p align="center">
  <img src="docs/assets/reze-logo.svg" width="112" height="112" alt="Reze logo">
</p>

<h1 align="center">Reze</h1>

<p align="center">
  Beautiful, fast Markdown notes for LaTeX, diagrams and step-by-step explanations.<br>
  Material 3 Expressive design, a pure Rust desktop app, no web engine. Free and open source.<br>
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

https://github.com/user-attachments/assets/6302ec51-e6c5-469f-87d5-e68e404cc9b6

<img src="docs/assets/readme/read-light.webp" width="100%" alt="Reze in its light theme: a Diffraction grating note with a callout, an equation, a diagram, a table and a folded Python block, beside the folder of notes">

<img src="docs/assets/readme/read-dark.webp" width="100%" alt="The same note in the dark theme, with the diagram’s ink recoloured to match">

<img src="docs/assets/readme/read-black.webp" width="100%" alt="The same note in the pure black theme">

Reze opens ordinary Markdown files and folders and renders the maths,
tables, diagrams and images in them natively. Two things set it apart:

- **It looks good.** One Material 3 Expressive design on Linux, Windows,
  Android and macOS: rounded, tonal surfaces, expressive shapes and motion,
  typeset maths and your choice of colour or a whole palette.
- **It is fast, with no web engine.** One GPU-drawn app in pure Rust for Linux,
  Windows and macOS, and Jetpack Compose on Android over the same Rust engine.
  It starts quickly and stays light: an alternative to Electron note apps such
  as Obsidian.

No vault, import step, account or note database: write in `.md`, carry a note
and its images in one portable `.reze` file to share, and export a typeset PDF
offline.

## Benchmarks vs Obsidian

The same 241 KB maths note, open in both apps in reading view:

<!-- bench:readme -->
| Large note (241 KB), Linux | Reze 1.0.1 + the memory fix now in 1.0.2 | Obsidian 1.16.2 | Reze |
|---|---:|---:|---:|
| Memory | 104 MB (+98 MB) | 421 MB (+136 MB) | 75% less |
| Note fully drawn | 0.27 s | 3.55 s | 92% sooner |
| Window shown | 0.18 s | 0.49 s | 63% sooner |
| CPU while scrolling | 4.0% | 49.5% | 92% less |
| CPU while idle | 0.0% | 1.2% | none for Reze |
| Wakeups while idle | 0.2/s | 28.8/s | 99% fewer |

Median of 5 runs, 27 December 2026, on an Intel Core i3-1315U laptop, 16 GB, Arch Linux, 1920×1080. Memory is PSS over every process of the app, without GPU memory, which is in brackets. The Linux memory figure (PSS) includes Reze's program and font files, which the system can drop at any time; the macOS and Windows figures leave such files out, so do not compare platforms. Obsidian shows the large note’s text well before its maths is typeset, and “Fully drawn” waits for the last change on screen, so its 3.6 s is later than when you could start reading. In an earlier run, 1.16.2 showed text after about 1.2 s and the older 1.15.1 had finished in 1.37 s. Scrolling is CPU use only, not smoothness. Obsidian animates each wheel step over several frames, and part of its higher figure pays for that motion.
<!-- /bench:readme -->

[Full benchmarks](https://reze.vexlor.dev/benchmarks) have a tab for each
platform, with the date and machine of every run. The notes, the scripts, every raw run and
the known limits are in [`benchmarks/`](benchmarks/README.md), and you can run
them on your own machine.

## Why it's different

- **Material 3 Expressive, everywhere.** The same considered design on every
  system, in light and dark, with Reze red or multicolour palettes such as
  Fuchsia and Marigold that tint the paper, ink and background together.
- **Native, not a web page in a window.** The desktop app draws text, LaTeX,
  tables and SVG on the GPU with GPUI and Rust. Android uses Jetpack Compose. Fewer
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

<img src="docs/assets/readme/step-card.webp" width="100%" alt="A step card in Reze on its first step, one term of a square wave, above a Mermaid diagram">

A ```` ```reze-steps ```` block becomes a deck you move through with the arrow
keys. Each step can hold maths, an image or GIF, code, a table or a Mermaid
diagram. Open one full screen to present it or follow along:

<img src="docs/assets/readme/steps-fullscreen.gif" width="100%" alt="A step card opened full screen in the light theme: the five folds of a paper boat slide past one by one, drawing on the left, words on the right">

See the [showcase note](docs/assets/showcase/fourier-series.md).

### Live, Source, Read and Split

<img src="docs/assets/readme/modes.gif" width="100%" alt="Switching between Read, Live, Source and Split on a Fourier series note: Live shows the LaTeX under the caret, Source shows Markdown, Split shows both, each with the floating formatting toolbar, and Read is fully typeset">

### Live mode

<img src="docs/assets/readme/live-mode.webp" width="100%" alt="Live mode: the equation under the caret shows its LaTeX source while the rest of the note stays typeset, with the formatting toolbar floating below">

### An agent that edits the open note

<img src="docs/assets/readme/agent-edit.webp" width="100%" alt="A callout explaining why every a_k is zero for the square wave, inserted by an AI agent under the coefficients table">

The callout above was written into the open note by an agent through Reze's
MCP server. The app checks the note's revision before applying an edit,
so it never overwrites what you are typing, and merges the change as one undo
step without reloading. The agent sees the open tabs and their full text,
including unsaved edits, and can ask for a picture of the note as it is on your
screen. On Android it also sees your selection.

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

The native Linux app ([1.0.2](https://github.com/YashMahawa/reze/releases/tag/v1.0.2), x86-64)
needs glibc 2.31 and a Vulkan or GL driver: Ubuntu 22.04, Debian 11, Fedora,
AlmaLinux 9, Arch, or newer.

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

### Android

Download
[`Reze-1.0.2-arm64-release.apk`](https://github.com/YashMahawa/reze/releases/tag/v1.0.2)
for most phones (Android 8 or newer, ARM64), or
`Reze-1.0.2-armeabi-v7a-release.apk` from the same release for older
32-bit ARM phones.

<img src="docs/assets/readme/android-reading.webp" width="240" alt="Reze on Android: Read mode in the Reze red palette, with a callout, a display equation and a chart"> <img src="docs/assets/readme/android-reading-dark.webp" width="240" alt="Reze on Android: Read mode in dark Reze red, with a callout, a display equation and a chart">

### Windows

Download
[`Reze-1.0.2-windows-x64.zip`](https://github.com/YashMahawa/reze/releases/tag/v1.0.2),
unzip it anywhere and run `Reze.exe`, or use the installer
`Reze-<version>-windows-x64-setup.exe` from the same release. Windows 10 or 11, x64. The app is
the same native GPUI app as on Linux and macOS
and is not code-signed yet, so SmartScreen may ask you to confirm.

### macOS

Download
[`Reze-1.0.2-macos-universal.dmg`](https://github.com/YashMahawa/reze/releases/tag/v1.0.2),
one native app (GPUI, on the same Rust engine) for Apple silicon and Intel,
macOS 11 or newer. Apple has not notarized Reze yet, so the first opening takes a
few extra clicks:

1. Open the downloaded `.dmg` file. A window shows the Reze icon and the Applications folder.
2. Drag the **Reze icon onto the Applications folder**.
3. Open **Applications** and double-click **Reze**.
4. A warning appears. Click **Done**. Do **not** click **Move to Bin**.
5. Open the **Apple menu → System Settings → Privacy & Security**.
6. Scroll down and click **Open Anyway** next to the message about Reze. Confirm if macOS asks.

You only do this once. After that Reze opens normally.

The last Qt build, **0.6.34**, stays on the
[0.6.34 release](https://github.com/YashMahawa/reze/releases/tag/v0.6.34).

Release checksums are in `SHA256SUMS` on each release. For update behaviour,
see [updates](docs/UPDATES.md).

### iOS and iPadOS

**Coming soon, about 80% done.** There is nothing to download yet.

<img src="docs/assets/readme/ios-reading.webp" width="240" alt="Reze on iPhone: Read mode in the Reze red palette, with a callout, a display equation and a chart"> <img src="docs/assets/readme/ios-reading-dark.webp" width="240" alt="The same note on iPhone in dark Reze red">

<img src="docs/assets/readme/ipad-split.webp" width="100%" alt="Reze on iPad in Split view: Markdown source on the left, the typeset note on the right">

## Platform status

| Platform | Interface | Version |
|---|---|---|
| Linux x86-64 | GPUI + Rust, Material 3 Expressive | 1.0.2 |
| Android 8+ ARM64 | Kotlin + Jetpack Compose | 1.0.2 |
| Windows 10/11 x64 | GPUI + Rust, Material 3 Expressive | 1.0.2 |
| macOS 11+ (Apple silicon, Intel) | GPUI + Rust | 1.0.2 |
| iOS and iPadOS 26+ | SwiftUI and UIKit + Rust core | Coming soon, about 80% done |

The interface is available in 20 languages.

## PDF export

<img src="docs/assets/readme/pdf-page.webp" width="320" align="right" alt="An exported PDF page of the Fourier series note with typeset equations and a table">

Export builds the PDF with a built-in Typst engine, offline: vector maths and
diagrams, tables that break across pages, and controls for page size, margins,
fonts and spacing. No browser print dialog.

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

<img src="docs/assets/readme/settings-appearance.webp" width="100%" alt="Settings, Appearance: workspace and fullscreen themes, the theme colour swatches and Expressive motion">

Theme colour starts on Reze red, a Material 3 palette like Android's (a main
colour, a partner for tabs and selection, a third for highlights). Multicolour
palettes such as Fuchsia and Marigold tint the paper and ink apart with a quiet
background pattern, and Lazy Sunday is for cat people.

<table>
  <tr>
    <td width="50%"><strong>Reze red</strong> · light</td>
    <td width="50%"><strong>Fuchsia</strong> · light</td>
  </tr>
  <tr>
    <td><img src="docs/assets/readme/palette-reze-light.webp" width="100%" alt="The Reze red palette in light mode"></td>
    <td><img src="docs/assets/readme/palette-fuchsia-light.webp" width="100%" alt="The Fuchsia palette in light mode: pink paper with fine diagonal lines"></td>
  </tr>
  <tr>
    <td><strong>Marigold</strong> · light</td>
    <td><strong>Lazy Sunday</strong> · light</td>
  </tr>
  <tr>
    <td><img src="docs/assets/readme/palette-marigold-light.webp" width="100%" alt="The Marigold palette: warm cream paper with orange accents and a faint grid"></td>
    <td><img src="docs/assets/readme/palette-lazy-sunday-light.webp" width="100%" alt="The Lazy Sunday palette: sleepy cats drawn behind the note"></td>
  </tr>
</table>

Custom themes go further: separate reader, sidebar and toolbar artwork and
styles for code, tables and callouts; see
[artwork credits](docs/media/themes/ARTWORK.md). Start from
[Lazy Sunday cats](public/themes/lazy-sunday-cats.reze-theme.json), or give
the [theme authoring guide](docs/THEMING.md) to an AI.

## AI agents: MCP and authoring skill

Settings → AI agents asks where your AI is. **On this computer**: press **Add**
next to your app, which also lets it reach your notes, then restart it (it runs
`reze --live-mcp`). **Somewhere else**: press **Get a link** and paste it into
claude.ai or ChatGPT. The link is your paired relay's, or a free Cloudflare
tunnel's; keep it private, since anyone who has it can read and edit your notes.
**Your devices** pairs phones and computers with your own relay, a free
Cloudflare Worker: run `node agent-relay/worker/setup.mjs` and open the setup
file it makes. The skill .zip, which teaches an agent Reze's note format, can be
exported from the same page; **Advanced** holds the tunnel, token and manual
setup. From a terminal, `reze agent mcp`
serves the open notes, `reze agent mcp --quick-tunnel` publishes them,
`reze agent --root DIR …` reads, edits and exports notes on disk, and
`reze engine` reads, packs and exports them without the app. See
[the agent interface](docs/AGENT-INTERFACE.md).

Give your agent the skill, with or without the app, so that it writes better
notes, cleaner diagrams and step cards, and good themes:

```sh
npx skills add https://github.com/YashMahawa/reze
```

It is also a Claude Code plugin (`/plugin marketplace add YashMahawa/reze`, then
`/plugin install reze@reze`), and `reze agent install-skill` installs it from the
app. See [the skill](skills/README.md).

## Build and contribute

Every Reze app is native; there is no web engine. The repository holds the
desktop app for Linux, Windows and macOS (`desktop/gpui`, Rust and GPUI), the
Android app (`android/`, Kotlin and Compose) and the shared Rust core and PDF engine (`reze-core/`). The agent CLI
and MCP server are part of the desktop app (`desktop/gpui/src/agent_cli`), and
`agent-relay/` (TypeScript)
is the small relay server for agent connections. Start with the [development guide](docs/DEVELOPMENT.md), the
[note format](FORMAT.md) and the [authoring reference](docs/AUTHORING.md).
Changes to rendering should be checked on a desktop and Android; changes to PDF
preparation should also cover the engine.

<details>
<summary>Desktop app quick start</summary>

Rust stable (1.98 or newer). Linux also needs the development packages listed in
the [development guide](docs/DEVELOPMENT.md).

```sh
cargo run --release --manifest-path desktop/gpui/Cargo.toml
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
