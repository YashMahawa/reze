# Themes

A theme is one JSON file, or a `.zip` holding `theme.json` and its pictures. It sets colours, corners, spacing, and a pattern or picture behind the page, on desktop and Android. It never changes a note, and it cannot set fonts, text size, CSS or scripts. PDFs keep their own look.

## Work in this order

1. **Pick one idea** and three words for it: "paper, forest, quiet". Take the colours from it.
2. **Set the page and text**, light and dark separately. A dark variant is its own palette, not the light one inverted.
3. **Choose one accent** for buttons, links and headings, with at most one supporting colour.
4. **Add at most one background**: a pattern or a picture, faint.
5. **Validate, import, and look** at a note with headings, a table, code, a callout and a diagram, in every variant.

## A complete theme

```json
{
  "format": "supermd-theme",
  "version": 1,
  "name": "Quiet forest",
  "variants": {
    "light": {
      "colors": {
        "surface": "#f6f4ec", "surface-low": "#ebe9dd", "surface-high": "#dde3d2",
        "text": "#24302a", "muted": "#56645b", "outline": "#b4bfae",
        "primary": "#2f6048", "on-primary": "#ffffff",
        "primary-container": "#cfe3d3", "on-primary-container": "#173425",
        "heading": "#28523d", "link": "#1f6350",
        "table-header-bg": "#2f6048", "table-header-text": "#ffffff"
      },
      "background": { "pattern": "dots", "color": "#2f6048", "opacity": 0.08, "spacing": 28 }
    },
    "dark": {
      "colors": {
        "surface": "#141a17", "surface-low": "#1c2420", "surface-high": "#2a3630",
        "text": "#dfe7e0", "muted": "#a9b8ad", "outline": "#4c5c52",
        "primary": "#9ed3b1", "on-primary": "#0f2c1d",
        "primary-container": "#2c4d3a", "on-primary-container": "#d3efdc",
        "heading": "#b5dfc3", "link": "#93d6c0",
        "table-header-bg": "#2c4d3a", "table-header-text": "#e4f5e9"
      },
      "background": { "pattern": "dots", "color": "#9ed3b1", "opacity": 0.14, "spacing": 28 }
    }
  },
  "metrics": { "controlRadius": 18, "contentRadius": 14, "paragraphSpacing": 1.2 }
}
```

`format`, `version` and `name` are required. `accent` (`blue`, `violet`, `rose`, `amber`) picks the base palette for anything you leave out. Leave out `black` to keep Reze's own pure black. Every colour is `#RRGGBB`; names, alpha and unknown fields are rejected.

## Colour

- `surface` is the page, `surface-low` the bars and cards around it, `surface-high` raised controls. Keep the three close, in even steps. Tint them slightly towards the theme's colour instead of using plain grey.
- Aim for 7:1 between `text` and `surface`, and at least 4.5:1 for `muted`, `link`, `heading` and every `on-` colour against its partner. Off-white pages and off-black text are easier on the eyes than pure ones.
- In dark variants use lighter, less saturated accents. Strong colour on dark glows.
- Keep the callout kinds recognisable: warning warm, danger red, tip and info different from both.
- The quieter buttons take a tint of `primary` over `surface-high`, so those two must look good together.
- Reze moves a colour that is too faint to read. If yours looks different in the app, its contrast was too low.

More roles, all optional: `code-`, `code-header-`, `inline-code-`, `python-`, `python-header-`, `python-run-`, `python-output-`, `python-error-`, `table-`, `table-header-`, `callout-` and `blockquote-` each take `bg` and `text`; `code-`, `python-`, `python-output-`, `table-` and `blockquote-` also take `border`. There are also `table-row-alt-bg`, `table-row-hover-bg`, `callout-tip`, `callout-warning`, `callout-danger`, `callout-info`, `callout-example`, and `syntax-keyword`, `syntax-string`, `syntax-number`, `syntax-function`, `syntax-builtin`, `syntax-attr`, `syntax-type`, `syntax-comment`. Set a pair together, and only when the default does not suit.

## Patterns

`background` belongs to a variant and sits behind the page.

| Field | Values |
|---|---|
| `pattern` | `dots`, `grid`, `diagonal`, `gradient`, `paws`, `none` |
| `color` | A colour of the theme, darker than a light page or lighter than a dark one |
| `opacity` | 0–0.25. Dots: 0.08 on light, 0.14 on dark. Paws: 0.10. Grid, diagonal and gradient: 0.05–0.08 |
| `spacing` | 12–192, default 24. Try 24–32 for dots and grid, 80–120 for paws |
| `size` | 8–64, paws only. Try 26–32 |
| `angle` | 0–360: the direction of a gradient, diagonal or paws |

Dots are tiny, so they can be stronger than lines, which cover far more of the page.

## Pictures

`artwork` places a picture behind the `reader`, `sidebar` or `toolbar`, for each variant.

```json
"assets": { "scene": "images/scene.jpg" },
"variants": {
  "light": {
    "artwork": {
      "reader":  { "image": "asset:scene", "fit": "cover", "opacity": 0.06 },
      "sidebar": { "image": "asset:scene", "fit": "cover", "opacity": 0.045 },
      "toolbar": { "image": "asset:scene", "fit": "cover", "opacity": 0.03 }
    }
  }
}
```

**Start from these opacities.** They are what the built-in *Lazy Sunday cats* theme uses for a full painting behind text:

| Behind | Light | Dark and black | Limit |
|---|---|---|---|
| `reader` | 0.06 | 0.05 | 0.25 |
| `sidebar` | 0.045 | 0.035 | 0.12 |
| `toolbar` | 0.03 | 0.025 | 0.12 |

A pale, simple picture, or one kept to a corner, can go to about 0.10–0.15 behind the page. A busy or high-contrast one should stay at 0.06 or below. If you notice the picture while reading a paragraph, lower it.

- `fit`: `cover` fills and crops, `contain` shows it whole, `tile` repeats it (`tileSize` 48–512). `position`: `center`, an edge such as `right`, or a corner such as `bottom-right`.
- Choose pictures with soft shapes, few colours and calm space where the text goes. Faces, lettering and fine texture fight with words. Take the palette from the picture so that they belong together.
- A tile must join at its edges. Give a small motif plenty of empty room, and use 96–160.
- Use one background: with a picture, leave `background` out.
- Use SVG for drawn motifs, WebP or JPEG for paintings and photographs, about 1600–2400 px on the long side. SVG may hold shapes, gradients and clip paths, but no text, links, filters, styles or scripts.
- Only use pictures the user made, supplied or has the right to share.

Zip `theme.json` with its pictures and name the zip after the theme. Limits: 32 MB zipped, 8 different pictures, 8 MB for each photograph, 1 MB for each SVG. A single `.json` can hold small pictures as `data:image/…;base64,…` instead (512 KB, or 128 KB for SVG).

## Shape and spacing

`metrics` is optional, and restraint shows. `controlRadius` 0–28, `contentRadius` 0–32 (14–18 is soft, 4–8 is crisp), `paragraphSpacing` 0.5–2.5 (1.1–1.3 reads well), `codePadding` 8–32, `headingWeight` 400–900, `headingTracking` −0.05–0.1, `tableBorderWidth` 0–3, `tableCellPadding` 4–24, `codeFontScale` 0.7–1.4. `codeRadius`, `pythonRadius` and `calloutRadius` (0–32), `tableRadius` and `blockquoteRadius` (0–24) override `contentRadius` for one part.

## Check and deliver

```sh
reze engine validate-theme < theme.json
```

It prints the full theme, or an `error` that names the field to fix. It reads JSON only: for a zip, the pictures are checked when it is imported.

The user imports the file under **Settings → Appearance → Custom theme → Import theme…**. Themes are not switched from a note, so do not claim to have applied one. Look at light, dark and black if you can; otherwise say which you have not seen. Then hand over the one file, with a sentence on the idea behind it.
