# Diagrams, charts and step cards

Look at `assets/diagram-example.png` in the skill folder first. It shows the target: few boxes, even spacing, large labels, one highlight, arrows that stop at the box. Its source is `assets/diagram-example.svg`; copy that as a starting point. If the user supplies a style to match, match theirs.

## Is a picture needed?

Draw when the reader would otherwise have to hold a shape in their head: parts and connections, a sequence between several actors, a hierarchy, a change of state, a trend, a geometry. Do not draw a list, a definition or something the sentence already makes clear. Say in one sentence what the figure must show. If that sentence has an "and", consider two figures.

| To show | Use |
|---|---|
| A process, a decision, parts and links | Mermaid `flowchart` |
| Messages between people or systems | Mermaid `sequenceDiagram` |
| Modes and what moves between them | Mermaid `stateDiagram-v2` |
| Data tables or types and their relations | Mermaid `erDiagram`, `classDiagram` |
| A schedule or a history | Mermaid `gantt`, `timeline` |
| Branching ideas | Mermaid `mindmap` |
| A curve, a trend, a relationship to explore | `reze-chart` |
| A binary tree or heap | `reze-tree` |
| Small graph states with fixed positions | `reze-diagram` |
| Exact geometry, labelled parts, anything the above lays out badly | An SVG file |
| Statistics, many points, 3D | A Python cell with Matplotlib |
| One thing changing over three or more states | `reze-steps` |

## Drawing cleanly

- **Few parts.** Five to nine boxes. Past that, group them or split the figure.
- **Short labels.** One to four words, sentence case. The explanation belongs in the note.
- **One reading direction.** Left to right for up to about five steps, top to bottom for more. Never both without a reason.
- **One highlight.** Neutral boxes, with one accent for the part the text is about. Add a colour only for a second meaning, and back it with a label, shape or dashed line.
- **Label the choice.** Both ways out of a decision carry words: `yes`, `no`.
- **No crossings.** Reorder the boxes until lines stop crossing. Lines pass behind boxes, never through text.
- **Even spacing.** Equal boxes, equal gaps, aligned centres.
- **Nothing twice.** No title inside the picture when the heading already says it, and no legend for something labelled directly.
- **Say what to notice.** One sentence beside the figure tells the reader what it shows.

## Mermaid

````md
```mermaid
flowchart LR
  ask["Request"] --> cache{"In cache?"}
  cache -- yes --> fast["Reply at once"]
  cache -- no --> db[("Database")] --> slow["Slow reply"]
  classDef key fill:#fde68a,stroke:#b45309,color:#1f2937
  class cache key
```
````

- Give nodes short ids and put the words in quotes: `db["Read (once)"]`. Unquoted brackets, colons and quotes break the block. Do not use `end` as an id.
- `["box"]`, `("rounded")`, `{"decision"}`, `[("store")]`, `(["start or end"])`.
- `-->` for flow, `-.->` for optional or indirect, `==>` for the main path if one needs weight.
- Use `subgraph name["Title"]` for real boundaries such as systems or teams, two or three at most.
- Leave out themes, init directives and per-node colours beyond one `classDef`: Reze colours the diagram to suit the page.
- Mermaid chooses the positions. When left and right, exact slots or alignment carry meaning, use `reze-tree`, `reze-diagram` or SVG.

## Charts

````md
```reze-chart
{
  "title": "Savings after x years",
  "x": { "min": 0, "max": 30, "label": "Years" },
  "y": { "min": 0, "max": 5000, "label": "Balance" },
  "series": [
    { "name": "With interest", "expression": "1000*(1+r/100)^x" },
    { "name": "Without", "points": [[0, 1000], [30, 1000]] }
  ],
  "sliders": [
    { "name": "r", "label": "Interest %", "min": 0, "max": 5, "step": 0.5, "value": 3 }
  ]
}
```
````

- Each series has a `name` and either an `expression` of `x` or a list of `points`. An optional `color` is `#RRGGBB`.
- Expressions know `x`, the slider names, `pi`, `e`, `+ - * / % ^` and `sin cos tan asin acos atan sqrt abs exp log log10 floor ceil round min max pow`. Write `2*x`, not `2x`. `log` is the natural logarithm.
- Name both axes, with units. Two or three series read well; the limit is 16.
- **Set `y` limits whenever a slider changes the height.** Without them the axis rescales and the change cannot be seen. Pick limits that still fit the curve at both ends of every slider.
- Add a slider only when moving it teaches something, and say what to try: "Raise the rate and watch when the lines part." One or two sliders is plenty; name each in words.
- A PDF, or another app, gets a still picture at the written values, so `value` must show a useful state.

## Trees and small graphs

````md
```reze-tree
{ "title": "After inserting 60", "values": [60, 30, 50, 10, null, 40], "highlight": [0] }
```
````

`values` is the tree level by level, at most 15 entries, with `null` for an empty place; the children of index `i` are `2i+1` and `2i+2`. `highlight` lists indices. Keep labels to about four characters so that they fit the circle.

In this block and the next, `title` is not drawn: it describes the picture for screen readers. Say what the figure is in the text beside it.

````md
```reze-diagram
{
  "title": "Visit order", "width": 520, "height": 220,
  "nodes": [
    { "id": "a", "label": "A", "x": 70, "y": 110, "state": "visited" },
    { "id": "b", "label": "B", "x": 260, "y": 60, "state": "active" },
    { "id": "c", "label": "C", "x": 260, "y": 160 },
    { "id": "d", "label": "D", "x": 450, "y": 110, "state": "muted" }
  ],
  "edges": [
    { "from": "a", "to": "b" }, { "from": "a", "to": "c" },
    { "from": "b", "to": "d" }, { "from": "c", "to": "d", "dashed": true }
  ]
}
```
````

- `width` 120–1200, `height` 80–1000. Positions are centres, at least 45 from an edge of the canvas. Leave 110 or more between neighbours.
- `state` is `normal`, `active`, `visited` or `muted`. `shape` is `circle` or `box`.
- Every node is the same small size: at most four characters in a circle, five or six in a box. Longer names need Mermaid or SVG.
- **Edges have no arrowheads and no labels.** If direction or a label matters, use Mermaid or SVG.
- `edges` is required, even as `[]`.

## SVG

Save it as `assets/name.svg` and refer to it like any picture. It must stand alone: no scripts, HTML, style sheets from elsewhere, web fonts or linked images.

- Start from a `viewBox` about 960 wide, with matching `width` and `height`. At that size use 24–30 for labels, never under 20, and lines of 3–5.
- Put boxes on a grid with equal sizes and gaps. Work out each arrow from the box edges: it starts at one edge and its tip ends just before the next. In the example each line stops 20 before the box and the arrowhead fills that gap, so the tip stays sharp.
- Paint in this order: lines, boxes, text. Centre text with `text-anchor="middle"`; the baseline sits about a third of the font size below the middle of the box.
- Allow about 0.6 of the font size for each character. If a label does not fit with 15 to spare on each side, widen every box.
- Crop to the drawing with about 20 around it, and leave the background empty.
- Use mid-tone or pale fills with dark text (`#1f2937` on `#f1f5f9`), and set every colour explicitly. Text needs 4.5:1 contrast against what is behind it, lines 3:1.

Reze's **Diagram appearance** setting starts on **Auto adapt**, which adjusts vector drawings to a light, dark or black page and keeps their hues. It cannot repair small text, overlaps or a missing arrow. PDFs are on white paper.

## Step cards

Use `reze-steps` when one thing passes through three or more states and the reader needs to study each: an algorithm trace, a derivation, a mechanism, a lab or software procedure where the screen changes. Two states read better side by side. Ordinary instructions stay a numbered list, and separate topics stay sections: cards hide everything but one step.

`````md
````reze-steps
# Adding 60 to a heap

60 climbs until its parent is larger.

## Put 60 in the first free place

```reze-tree
{ "values": [50, 30, 40, 10, 20, 60], "highlight": [5] }
```

60 is larger than its parent, 40, so the rule is broken.

## Swap 60 with 40

```reze-tree
{ "values": [50, 30, 60, 10, 20, 40], "highlight": [2] }
```

60 is still larger than its parent, 50.

## Swap 60 with 50

```reze-tree
{ "values": [60, 30, 50, 10, 20, 40], "highlight": [0] }
```

60 is at the top and every parent is at least as large as its children. Done.
````
`````

- An optional `# Title` and a sentence of introduction, then one `##` heading per step. Use four backticks outside when a step contains a fenced block. A step can hold any Markdown except another deck.
- **One change per step.** The heading names the action or state ("Swap 60 with 40", never "Step 2"; Reze numbers them).
- **One visual, then one to three short lines** saying what changed and why. Longer reasoning goes in the note around the deck.
- **Hold everything else still:** same kind of figure, size, positions, colours and names in every step, so the eye sees only the change. Highlight what just moved.
- Start with the state before anything happens or the first action, and end on the finished state with the check that it is right.
- Three to eight steps is comfortable; the limit is 60. Split a long trace by phase.
- A PDF prints every step in order, so a step must not say "click next".

`reze-step-grid` takes the same content. JSON decks in old notes still work; write new ones in Markdown.

## GIFs

Animate only when the movement itself is the lesson (a search narrowing, a packet travelling, a shape turning) or when a note or cover wants one quiet illustrative scene. Prefer step cards when each state deserves as long as the reader likes. Say before the animation what to watch and after it what it showed.

### Making one

Reze draws it from SVG frames; no Python, ffmpeg or browser is needed. Write a specification and call `document_animate` (MCP), or:

```sh
reze agent --root DIR animate note.md move.json --revision SHA --name move --preview look.png
reze agent --root DIR render-gif move.json move.gif --preview look.png    # just the file
```

```json
{"width": 1280, "background": "#fbf6ef", "frames": [
  {"svg": "<svg …>start</svg>", "delay_ms": 1800, "tween": 8},
  {"svg": "<svg …>end</svg>", "delay_ms": 2400, "tween": 6}
]}
```

- `frames`: draw **key poses only**. `tween: n` adds n in-between frames gliding to the next pose (the last one glides back to the first). `ease` is `in-out` (default), `linear`, `in` or `out`; `tween_delay_ms` is 40; `delay_ms` is how long the pose is held. `svg_path` reads a frame from a file. `hidden: true` makes a frame a target that is not shown itself.
- Two poses can glide only if they are the **same markup differing only in numbers and `#rrggbb` colours**. So keep every element in every pose and hide it with `opacity="0"`; never add, remove or reorder elements, and never change words. To change a caption, put all captions in every frame and move their opacity.
- `width` is in pixels (default twice the SVG's, at most 1280). `loop: false` plays once. Attaching returns the `markdown` to insert with `document_patch`. To redo one, call again with `replace: true` (`--replace`).
- Limits: 240 shown frames, 60 s, 8 MB, and frames × width × height × 4 bytes within 128 MB (the width is lowered for you when you do not set it).

### Making a good one

1. **Hold the key frames** (1.5–3 s when there is something to read) and move quickly between them (0.3–0.5 s, eased). The first frame must make sense alone: it is what a PDF prints.
2. **One thing moves at a time**, or one idea. Everything else holds perfectly still.
3. **Label directly and large**: at least 15 px in a 640 px wide drawing, inside the frame, never crossing another label. Fade a caption out before the next fades in (add a pose between them with neither), so words never overlap.
4. **Colours**: give the drawing its own opaque background so it reads in light and dark themes; flat fills, a few colours, one accent for what matters. No gradients, shadows or photographs: they band and bloat a GIF.
5. **Loops**: scenery that cycles should be seamless. Shift a wave by exactly one wavelength over the loop (`ease: "linear"`, ending on a `hidden` pose), and make bobbing things follow a sine sampled at 8 poses.
6. **Small**: 2–10 s, usually under 1 MB.
7. **Look at the sheet it returns** (or `--preview`): check every pose, then fix and replace.

### Worked examples

- `assets/gif-explain.json`: binary search in three looks. Fixed boxes, markers that slide, discarded values fading, one caption at a time through a caption-free pose, the finding held longest.
- `assets/gif-scene.json`: a lighthouse at dusk that loops without a seam. Concentric flat rings for the sky, four wave layers each moving a whole wavelength, stars, beam and boat on sines, eight linear poses and a hidden ninth that closes the loop.

Render either to study it: `reze agent --root . render-gif gif-scene.json scene.gif`.

## Look at it, then fix it

Render each new or changed figure and every step, then view the picture itself at the size it will be read. Check:

1. Is every word readable without zooming, and inside its box?
2. Does any line cross text or another line, or stop short of its box?
3. Does each arrow point the right way, and does each decision label its ways out?
4. Is anything clipped, or is there a wide empty margin?
5. Does the figure agree with the text and the numbers, in every step?
6. Does it still read on a dark page and on white paper?

Fix and render again until the answers are right. Usual cures: fewer boxes, shorter labels, the other direction, two figures instead of one. Leave out file names, ids and debugging captions.
