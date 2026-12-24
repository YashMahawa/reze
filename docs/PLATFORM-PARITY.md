# Platform parity

Reze is one product on four platforms with two apps: one desktop app for
Linux, Windows and macOS (`desktop/gpui`) and one Android app. Two goals are
held equal everywhere:

- **Fast, with no web engine.** The desktop app draws on the GPU with GPUI,
  and Android uses Jetpack Compose. There is no Electron, no WebView and no DOM
  printing; PDF export uses the Rust/Typst engine.
- **Material 3 Expressive design.** The same palettes (Reze red, Fuchsia,
  Marigold and the others), shapes, Manrope reading type, icons (Material
  Symbols Rounded, weight 600) and motion on every platform, adapted to each
  platform's input: touch targets and bottom sheets on Android, hover,
  tooltips and dialogs on desktop.

## What is shared

One Rust core (`reze-core`) parses Markdown and portable SMD into the same
document model (`reze_document`), typesets formulas, renders Mermaid and SVG,
runs the PDF engine and checks LaTeX. Features built on that model behave
the same everywhere by construction: callouts and their folding, equation
numbers and `\ref` links, footnotes, tables, task lists, `<details>`,
block references and the reading-time count.

## Features by platform

✓ shipped · ◐ partial · ✗ not yet

| Feature | Linux | Windows | Android | macOS |
|---|---|---|---|---|
| Live, Source, Read | ✓ | ✓ | ✓ | ✓ |
| Split view | ✓ | ✓ | ✓ (tablet width) | ✓ |
| Tabs, multiple windows | ✓ | ✓ | ✓ (Android tasks) | ✓ |
| Unsaved drafts survive restarts and crashes (every window) | ✓ | ✓ | ✓ | ✓ |
| Reload a note another program changed | ✓ (asks first) | ✓ | ✓ (asks first) | ✓ (asks first) |
| Raw HTML in notes (align, image sizes, sub/sup, kbd, `<details>`) | ✓ | ✓ | ✓ | ✓ |
| Formulas, Mermaid, SVG, plots | ✓ | ✓ | ✓ | ✓ |
| Callout boxes | ✓ | ✓ | ✓ | ✓ |
| Foldable callouts (`[!kind]-` / `+`) | ✓ | ✓ | ✓ | ✓ |
| Equation numbers (`\tag`) and `\ref`/`\eqref` links | ✓ | ✓ | ✓ | ✓ |
| Find (match case, whole word, regex) and replace | ✓ | ✓ | ✓ | ✓ |
| Reading font and reading width | ✓ | ✓ | ✓ | ✓ |
| Hanging indents for wrapped list/quote lines | ✓ | ✓ | ✓ | ✓ |
| Palettes, four-tone Reze red swatch | ✓ | ✓ | ✓ | ✓ |
| Lazy Sunday cat sound | ✓ | ✓ | ✓ | ✓ |
| PDF export | ✓ | ✓ | ✓ | ✓ |
| Python cells (NumPy, Matplotlib) | ✓ system Python | ✓ system Python | ✓ bundled Python, packages on demand | ✓ system Python |
| Spelling and basic grammar | ✓ | ✓ | ✓ | ✓ |
| Typewriter scrolling (Source and Live) | ✓ | ✓ | ✓ | ✓ |
| Screen reader support | ◐ (AccessKit) | ◐ (AccessKit) | ✓ (TalkBack) | ◐ (AccessKit) |
| AI agents (MCP) | ✓ | ✓ | ✓ | ✓ |

Since 0.9 the three desktop columns are one app. Its interface is new in 0.9
and has not been checked on every screen of every system.

## Honest platform differences

- **Sharing.** Android uses the system share sheet with read-only links.
  Desktop prepares a copy to share; there is no system share sheet.
- **Python.** Android bundles Python itself; NumPy, Matplotlib and other
  packages download on demand (Settings › Python, or Install in a cell) and
  then work offline. Android builds are checked against SHA-256 digests the
  app pins. Desktop uses the Python or virtual environment you choose.
- **Changed files.** Every app reloads a note another program changed when
  it has no unsaved edits, and asks before overwriting when it has.
- **Windows and tabs.** Desktop tabs drag between windows and detach into new
  ones. Android opens a new window as its own task; Android decides where it
  goes, and tabs do not drag between Android windows.

## How parity is checked

| Platform | In CI | By hand |
|---|---|---|
| Linux, Windows, macOS | `desktop.yml` (called by `ci.yml`): tests, release build, a smoke run in every mode with screenshots | the app on a real desktop |
| Android | `ci.yml`: unit tests and build | the x86_64 emulator |
