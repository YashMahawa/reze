# Custom themes

Reze themes are small, editable JSON files, zipped together with their pictures when they have any. A single file styles native desktop and Android controls and the reading pane: light/dark palettes, typography, code blocks, callouts, corners and background patterns. You can write one yourself or give this guide and an exported template to an AI.

Themes never change a note, its images, or its portable assets. Reading font, text size, width, zoom and PDF layout remain normal user settings. Themes do not execute CSS, JavaScript, Python or QML, and cannot fetch fonts, pictures or other network resources.

Image appearance remains a separate, opt-in viewing setting. **Auto adapt** adapts neutral ink and paper to the current accent and page while preserving readable colours. For SVG diagrams it checks labels against local node backgrounds and adjusts poorly contrasted coloured marks without flattening their hue. For raster images it adapts near-neutral pixels and retains colourful pixels. **Theme monochrome** uses accent-and-paper colours, retaining local label contrast in SVGs. **Separate from theme** preserves original pixels and adds a legible backing and edge instead of boosting image contrast. Images have their own setting; **Diagram appearance (SVG, Mermaid & charts)** groups vector drawings, Mermaid, chart plots and Python SVG figures. Existing SVG preferences carry over automatically. Original is the default. These are display variants, never rewrites of assets, Mermaid source or PDF sources. Mermaid styling stays inside an inert vector image instead of entering the application's stylesheets; changing appearance reuses cached geometry rather than laying the diagram out again.

The lock immediately after the fullscreen button keeps the document horizontally centered while scrolling and zooming. It starts enabled, is remembered across launches, and can be unlocked for free horizontal movement. It does not lock graph or image-viewer cameras. Pinned recent notes use a small indicator only; pin/unpin via right-click on desktop or long press on Android.

## Export, import and share

A theme always travels as **one file**, and the same file opens on the desktop and on Android.

| Theme | File |
|---|---|
| Colours, metrics and built-in patterns only | `Name.json` |
| With pictures (background art, tiles, sidebar or toolbar art) | `Name.zip`: `theme.json` plus the pictures, named by relative path |

- **Export:** Settings → Appearance → Custom theme → **Export theme…** (**Export template…** when no theme is active). Reze picks `.json` or `.zip` itself.
- **Import:** **Import theme…** and choose either file. The theme is copied into Reze's own data folder, so the original can be moved or deleted.
- **Name:** an imported theme is named after its file (`Night ink.zip` → "Night ink"). A name already in use gets a number ("Night ink 2"); nothing is ever overwritten. Importing exactly the same theme again just selects it.
- **Your themes:** every imported theme is listed there, to choose, rename or remove.

## Start with a template

Settings → Custom theme → Theme authoring guide opens this reference inside the app, even offline.

1. Export a template (or the active theme).
2. Edit the JSON in any text editor, or ask an AI to edit it using this reference.
3. To add pictures, put `theme.json` and the pictures in a folder and zip it (see below).
4. Choose **Import theme…**, then switch workspace and fullscreen appearance to check the light, dark and pure-black variants.

Example files are in [`public/themes`](../public/themes). The `format` field is authoritative, not the file name. UTF-8 with or without a BOM is accepted. A JSON theme is limited to 2 MiB, including any embedded artwork. Unknown properties, invalid colors, unsupported versions and out-of-range values are rejected, rather than silently ignored.

## Theme packages (.zip)

```text
Paper forest.zip
├── theme.json
└── images/
    ├── forest.jpg
    └── leaf.svg
```

```json
{
  "format": "supermd-theme",
  "version": 1,
  "name": "Paper forest",
  "assets": { "forest": "images/forest.jpg", "leaf": "images/leaf.svg" },
  "variants": {
    "light": {
      "colors": { "surface": "#f4efe2", "text": "#263026" },
      "artwork": {
        "reader": { "image": "asset:forest", "fit": "cover", "opacity": 0.18, "position": "bottom" },
        "sidebar": { "image": "asset:leaf", "fit": "tile", "tileSize": 96, "opacity": 0.08 }
      }
    }
  }
}
```

- Paths are relative to `theme.json`. `image` may name a path directly or an `asset:` entry.
- The JSON is `theme.json` (or the only `.json` in the zip), at the top or inside the single folder everything is in, so zipping a folder by hand works.
- Only `.json`, `.svg`, `.png`, `.jpg`, `.jpeg` and `.webp` files are allowed. macOS and Windows clutter (`__MACOSX`, `.DS_Store`, `Thumbs.db`) is ignored. Pictures the theme does not use are not kept.
- Limits: zip 32 MiB, 48 MiB unpacked, 64 files; up to eight different pictures; raster pictures 8 MiB, 24 megapixels and 8192 px per side; SVG 1 MiB.
- A zip with absolute paths, `..`, links or encrypted entries is rejected.

```json
{
  "format": "supermd-theme",
  "version": 1,
  "name": "Copper grid",
  "accent": "amber",
  "variants": {
    "light": {
      "colors": {
        "surface": "#eadfd1",
        "surface-low": "#e0d0bb",
        "surface-high": "#ceb79a",
        "text": "#30251b",
        "heading": "#56351e",
        "link": "#6f3d1e"
      },
      "background": {
        "pattern": "grid",
        "color": "#794d2b",
        "opacity": 0.045,
        "spacing": 28,
        "angle": 0
      }
    }
  },
  "metrics": {
    "controlRadius": 18,
    "contentRadius": 12,
    "paragraphSpacing": 1.25,
    "codePadding": 18,
    "headingWeight": 750,
    "headingTracking": -0.02,
    "textTracking": 0,
    "tableBorderWidth": 1
  }
}
```

## Root fields

| Field | Meaning |
|---|---|
| `format` | Required: exactly `supermd-theme`. |
| `version` | Required: integer `1`. |
| `name` | Required: 1–80 printable characters; no control characters or `<`/`>` brackets. Plain text, not markup. |
| `accent` | Optional base palette: `blue` (default), `violet`, `rose`, or `amber`. |
| `variants` | Optional object containing any of `light`, `dark`, `black`. |
| `metrics` | Optional layout/style values from the table below. |
| `assets` | Optional reusable pictures, up to eight named entries: a path inside the zip, or an embedded `data:` URI in a JSON theme. |

The base palette supplies every unspecified role. Workspace and fullscreen settings still choose the appearance mode. System mode selects the variant using the OS's light/dark preference. An omitted `black` variant retains the built-in neutral pure-black palette, not the dark variant. Your manual/system accent preference is remembered but an imported theme's `accent` takes priority until Reset to built-in.

Each variant accepts `colors`, `background` and `artwork`. Colors must be opaque six-digit `#RRGGBB` strings. No named colors, alpha channels, CSS expressions, selectors, stylesheet imports or remote URLs are supported.

## Color roles

| Roles | Scope |
|---|---|
| `primary`, `on-primary` | Native selected controls, actions and their text; reader accent. |
| `primary-container`, `on-primary-container` | Native tonal/selected containers. |
| `surface`, `surface-low`, `surface-high` | Reading paper, surrounding chrome/sidebar, raised controls. |
| `text`, `muted`, `outline` | Shared foreground, secondary text and separators. |
| `heading`, `link` | Reading headings and links. Visited links remain visually distinct. |
| `code-bg`, `code-text`, `code-border` | Rendered code blocks. Left out, code cards take the tables' colours: `surface-high` for the header, `surface-low` for the body, `outline` between them. Syntax colours are moved just enough to stay readable on the fill. |
| `callout-tip`, `callout-warning`, `callout-danger`, `callout-info`, `callout-example` | Reader callout accents. Related types share each family: success/check; caution; error/failure; question; abstract/summary. |

### Independent component styling

The following additional roles require Reze 0.6.3 or newer. Put them inside
each variant's `colors`, alongside the existing roles—not inside a CSS string or
an extra `components` object. Desktop and Android use the same names. The
[Lazy Sunday cats example](../public/themes/lazy-sunday-cats.supermd-theme.json)
supplies a complete light/dark theme to start from.

| Roles | Scope |
|---|---|
| `code-header-bg`, `code-header-text` | Ordinary folded-code header and Copy control. |
| `inline-code-bg`, `inline-code-text` | Inline code, independent of fenced blocks. |
| `python-bg`, `python-text`, `python-border` | Python source and cell container; falls back to the ordinary code palette. |
| `python-header-bg`, `python-header-text` | Python header and Copy text, independent of the source. |
| `python-run-bg`, `python-run-text` | Run button only, not Copy or other app buttons. |
| `python-output-bg`, `python-output-text`, `python-output-border` | Output panel; generated images keep their original colours. |
| `python-error-bg`, `python-error-text` | Failed-cell output, falling back to the output panel and normal error colour. |
| `table-bg`, `table-text`, `table-border` | Table body surface, text and cell borders. |
| `table-header-bg`, `table-header-text` | Header row, independent of the body. |
| `table-row-alt-bg`, `table-row-hover-bg` | Alternating even rows and hover surface. No motion or layout changes. |
| `callout-bg`, `callout-text` | Common callout surface/body text; family accent roles still distinguish tips, warnings, etc. |
| `blockquote-bg`, `blockquote-text`, `blockquote-border` | Ordinary blockquotes, not callout containers. |
| `syntax-keyword`, `syntax-string`, `syntax-number`, `syntax-function`, `syntax-builtin`, `syntax-attr`, `syntax-type`, `syntax-comment` | Rendered-code syntax categories. Source editing retains the editor's normal syntax theme. |

Component text is checked against its own surface, not just the page colour.
Syntax colours are checked independently for Python and ordinary blocks, so a
dark Python well can coexist with light fenced code. If table stripes and hover
colours have no common legible foreground, they are aligned with the body.
Choose coherent palettes for faithful results; contrast safeguards may replace
an unreadable foreground. Reset clears every component override. Changing just
component colours preserves existing math nodes and reading layout.

For example, this gives Python a forest-coloured source well, pale output and a
peach Run button without recolouring the rest of the page:

```json
"colors": {
  "python-bg":"#1c3036", "python-text":"#e7ede1",
  "python-header-bg":"#314c49", "python-header-text":"#e0e8d5",
  "python-output-bg":"#e1e9da", "python-output-text":"#283f35",
  "python-run-bg":"#f0c392", "python-run-text":"#3f3023",
  "table-header-bg":"#3a594b", "table-header-text":"#f1ebd6",
  "table-row-alt-bg":"#e8dfca", "table-border":"#9c8b6d"
}
```

Core native text pairs are corrected to readable contrast. If supplied paper/chrome colors are so far apart that no common readable foreground exists, chrome surfaces are aligned with the paper. Reader heading/link/callout and code text also receive contrast safeguards. Choose coherent surfaces yourself for the most faithful result. Patterns should be subtle enough not to compete with equations and text.

Android retains native Material component behavior and platform-specific control shapes. Desktop exposes action-button/segmented-control corners; Android's shape system applies corner preferences to components that use its theme shapes. A theme is not an arbitrary replacement for either platform's layout or gesture model.

## Metrics

All are optional finite numbers. Pixels are logical CSS px in the reader and native logical units for controls, so they adapt to screen density.

| Field | Range | Purpose |
|---|---|---|
| `controlRadius` | 0–28 | Native themed component corners. |
| `contentRadius` | 0–32 | Reader code, callout, image and chart corners, px. |
| `paragraphSpacing` | 0.5–2.5 | Paragraph margins, em. |
| `codePadding` | 8–32 | Code-block padding, px. |
| `headingWeight` | 400–900 | Heading font weight. |
| `headingTracking` | −0.05–0.1 | Heading letter spacing, em. |
| `textTracking` | −0.03–0.1 | Reading text letter spacing, em. |
| `tableBorderWidth` | 0–3 | Table cell border width, px. |
| `codeRadius`, `pythonRadius`, `calloutRadius` | 0–32 | Independent component corners, px. |
| `tableRadius`, `blockquoteRadius` | 0–24 | Table/blockquote corners, px. |
| `tableCellPadding` | 4–24 | Vertical cell padding, px; horizontal padding is 1.3 times this. |
| `tableHeaderWeight` | 400–900 | Table-header font weight. |
| `codeFontScale` | 0.7–1.4 | Code size relative to the document, em. |
| `pythonSourceMaxHeight` | 8–60 | Scrollable Python source height, em. Output remains separate. |
| `codeBorderWidth`, `pythonBorderWidth` | 0–3 | Independent component borders, px. |
| `blockquoteBorderWidth` | 0–8 | Blockquote leading edge, px. |

The component-specific radius overrides `contentRadius` for that component.
`table-border` is a colour, while `tableBorderWidth` is a numeric metric; both can
be used together. New component metrics also require 0.6.3 or newer.

Reading fonts and sizes are deliberately not overridden by theme files; import/select fonts in normal reading settings. PDF font and spacing choices remain in Export/Share.

## Background patterns

`background` draws one of Reze's own patterns (for a pattern from your own picture, use artwork with `"fit": "tile"`). It belongs to a variant and affects the reading area's background, not images, native toolbars or export output.

Omit it or set it to `null` to leave the paper undecorated. Unspecified colors and metrics keep their normal app styling.

| Field | Allowed values |
|---|---|
| `pattern` | Required: `none`, `dots`, `grid`, `diagonal`, `gradient`, `paws`. |
| `color` | Required: `#RRGGBB`. |
| `opacity` | 0–0.25; default 0.06. Visibility: 0 hides the pattern. Around 0.06–0.12 is usually comfortable for reading. |
| `spacing` | 12–192 logical px; default 24. Distance between repeats, unused for a gradient. For paws try 80–120. |
| `size` | 8–64 logical px; default 24. Paw size, independently adjustable from spacing; capped at 80% of pitch to prevent overlap. Other patterns ignore it. |
| `angle` | 0–360 degrees; default 0. Paw rotation or gradient direction; diagonal uses 45° when 0 is specified. |

Patterns use fixed gradients or a tiny application-owned SVG repeat tile for paws. Theme files cannot supply image URLs, SVG markup, CSS or scripts. There are no animations, overlays that intercept input, or expensive custom shaders. Normal text selection, search, hyperlinks, zoom and touch gestures keep working. Background-only changes do not reparse the note or remeasure its text.

For a cat-paw reading background, use this in either variant and edit its visibility, size and spacing independently:

```json
"background": {"pattern":"paws","color":"#97674b","opacity":0.10,"size":28,"spacing":96,"angle":342}
```

Paw backgrounds require a build with the `paws` pattern extension; older releases reject the unsupported pattern and keep their last valid theme.

After selecting or importing a theme, **Settings → Custom theme → Reading background** provides a pattern picker and visibility, paw-size and spacing sliders on desktop and Android. Visibility 0 hides the pattern. **Use theme's background settings** restores the theme's original values, and switching, importing, reloading or resetting a theme clears temporary pattern overrides automatically. These viewing-only adjustments never edit the imported file, reader artwork opacity, exported themes, shared theme files or starter templates; Android Share opens the system share sheet with the unmodified portable JSON file, and Desktop Share saves that same portable file for sending through your preferred app. Import that file on either platform; no CSS plugins or extra assets are required.

## Scene artwork, not just repeating patterns

Each variant can carry different artwork for the reading pane, sidebar and toolbar. A composed scene is shown once, not stamped repeatedly. Artwork is optional and off in the built-in appearance. The bundled Lazy Sunday cats theme shows original artwork; use only artwork you have permission to share.

```json
"artwork": {
  "reader": {"image":"data:image/svg+xml;base64,...", "opacity":0.10, "fit":"cover"},
  "sidebar": {"image":"data:image/png;base64,...", "opacity":0.06, "fit":"contain"},
  "toolbar": {"image":"data:image/svg+xml;base64,...", "opacity":0.04, "fit":"cover"}
}
```

A zip is the easy way to add pictures. A single JSON file can instead embed small ones, as above: replace the placeholder with the base64-encoded image bytes. Vector art (static SVG) and raster artwork (PNG, JPEG and WebP) are supported. An embedded raster picture is limited to 512 KiB, four megapixels and 4096 pixels per side, an embedded SVG to 128 KiB and 5000 XML nodes; packaged pictures have the larger limits above. SVG scripts, events, HTML, text/font loading, links, embedded sub-images, CSS, filters, animation and external resources are rejected. SVG gradients, shapes and local clipping paths are allowed. Animated PNG/WebP and other animated formats are not supported. Image types must match their bytes; renaming an extension is not enough. URLs are not fetched. Unsupported or invalid themes leave the last valid appearance active.

For detailed artwork reused across areas or modes, add an optional top-level `assets` dictionary (up to eight images). The artwork's `image` then references `asset:` followed by the dictionary key:

```json
"assets": {
  "painting": "data:image/jpeg;base64,...",
  "line-art": "data:image/svg+xml;base64,..."
},
"variants": {
  "dark": {
    "artwork": {
      "reader": {"image":"asset:painting", "opacity":0.18, "fit":"contain", "position":"right"},
      "sidebar": {"image":"asset:line-art", "opacity":0.08, "fit":"cover"},
      "toolbar": {"image":"asset:painting", "opacity":0.04, "fit":"cover", "position":"top"}
    }
  }
}
```

Asset keys use 1–64 letters, numbers, hyphens or underscores. Missing references are rejected. Assets are stored once in exported/shared theme files and work offline after importing on either platform. Include only artwork you have permission to redistribute; bundled fan-style vector examples do not grant rights to third-party franchise illustrations.

`fit` is `cover` (fills and crops), `contain` (fits the whole composition) or `tile` (repeats it; optional `tileSize`, 48–512 logical px wide, default the picture's own width). Optional `position` is `center` (default), `left`, `right`, `top`, `bottom`, `top-left`, `top-right`, `bottom-left` or `bottom-right`. `opacity` is 0–0.25, default 0.06; sidebar and toolbar artwork is additionally capped at 0.12 to keep controls readable. A low ceiling keeps text readable over any picture. The reading pattern visibility slider adjusts only repeating background patterns and leaves reader and native artwork opacity untouched. Pictures are decoded once, no larger than the screen shows them, and cached; nothing animates, so a background costs nothing while the app is idle. Artwork stays outside notes and PDFs, but travels with the exported theme.

## Editing, persistence and recovery

Imported themes are Reze's own copies. To change one, edit your file and import it again: the changed theme is added beside the old one, which you can then remove. On Android, a JSON theme whose document provider announces changes also reloads by itself while it is active (or with **Reload file**); a moved or deleted original changes nothing.

Removing a theme, or choosing Built-in appearance, never touches your files, notes or fonts.

## PDF and portable notes

Themes are viewing preferences, not part of `.reze` (or old `.smd`/`.fmd`) documents. An exported `.reze` note does not change another person's app theme. PDF remains controlled by the Export/Share options: normal PDFs keep their standard typeset appearance; themed PDF uses its existing accent option, not custom patterns, UI corners or reading metrics. No browser DOM screenshot/print path is introduced.

## AI authoring request

Give an AI this guide plus a template, then describe your desired palette and pattern. For example:

> Produce one valid Reze version-1 theme JSON file, with no commentary or code fences. If I give you picture file names, list them under `assets` as relative paths (I will zip them with the JSON as theme.json). Use only the documented fields, color roles and ranges. Make coherent light and dark palettes with readable controls, a subtle background pattern, restrained heading typography, and a neutral pure-black mode by omitting its variant. Keep reading fonts and sizes under the user's control. Do not add CSS, scripts, URLs or unsupported fields.

Validation errors identify the unsupported field/range. Fix the file and retry; there is no need to alter the application or a document. Developers can validate without launching the GUI:

```sh
reze engine validate-theme < "My theme.supermd-theme.json"
```

The result contains either `theme` (canonical, default-filled JSON) or `error`. Both desktop and Android use this same native validator.

## Release separation

Theme support is delivered separately from the [0.5.2 reliability release](https://github.com/YashMahawa/reze/releases/tag/v0.5.2), whose tested installers remain available. Use Reset to built-in first if a theme feels wrong. Android normally prevents installing an older version over a newer one; do not uninstall to experiment with rollback unless your notes and recovery data are safely backed up.
