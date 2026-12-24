# Writing notes

For every kind of note: documentation, how-to guides, meeting notes, reports, summaries, plans, reference sheets and study notes.

## Before writing

Work out four things from the request and the material: who reads it, what they will do with it, how much they already know, and where it will be read (Reze, Obsidian, GitHub, PDF). Then write the headings alone. If the headings read in order do not tell the story, fix them before adding text.

Use only what the sources support. Mark a gap as a gap rather than filling it with something plausible, and keep numbers, names, dates and quotations exact.

## Structure

- One `#` title, `##` sections, `###` only when a section really has parts. Do not skip levels.
- Open with the answer, decision or main idea in one to three sentences. A reader who stops there should still have got the point.
- Make headings say something: "Why the cache misses" beats "Analysis".
- One idea per paragraph, usually two to five sentences, with the point in the first.
- Define a term where it first appears, then use the same word for it every time.
- Give a concrete example straight after an abstract statement.
- Add a contents list only when a note is long enough to need scrolling to find things.

### Shapes that work

| Note | Sections, in order |
|---|---|
| Concept or explanation | The idea in a sentence, why it matters, how it works, an example, where it breaks down |
| How-to guide | What you end up with, what you need, numbered steps each with its expected result, what to do if it fails |
| Reference | What it covers, a table or short entries in a predictable order, one example each |
| Meeting | Decisions, actions with owner and date, open questions, then the discussion |
| Report or proposal | Conclusion or request, evidence, options compared, risks, next step |
| Book, paper or talk summary | The claim, the argument for it, evidence worth keeping, your own doubts, what to do with it |
| Plan or project | Goal and how you will know it is met, current state, task list, risks |
| Journal or quick note | A dated heading and plain paragraphs; leave it light |

These are starting points. Drop any section that would be empty.

## Choosing the form

| The content is | Use |
|---|---|
| Reasoning, cause and effect, a story | Paragraphs |
| Separate items in no order | Bullets, parallel in form, one level deep where possible |
| Actions in order | A numbered list |
| Several things compared on the same points | A table |
| Things to tick off | `- [ ]` tasks |
| Parts and how they connect | A diagram |
| Numbers with a trend | A chart |
| One thing changing state by state | Step cards |
| Something the reader must not miss | One callout |
| An answer to try before seeing | A folded callout |

Tables hold short cells: words and numbers, not paragraphs. Put what is compared down the side and the points of comparison across the top, right-align numbers with `--:`, and put the unit in the header. Up to about five columns stays readable on a phone.

## Syntax

All of this renders in Reze on screen and in its PDFs.

**Text.** `**bold**` for the few words a skimming reader needs, `*italic*` for emphasis or titles, `==highlight==` rarely, `~~strike~~`, `` `code` `` for things typed literally, `H~2~O` and `x^2^`, `<kbd>Ctrl</kbd>` for keys.

**Links.** `[text](https://…)`, `[section](#section-heading)` with the heading in lowercase and spaces as hyphens, `[[Another note]]`, `[[Another note#Heading]]`, `[[Another note|shown text]]`. Make link text say where it goes.

**Footnotes.** `claim[^1]`, and on its own line `[^1]: the source or aside`.

**Pictures.** `![What the picture shows](assets/name.png)` on its own line, with a relative path. Never `data:` URLs or absolute paths. `<img src="assets/name.png" width="320">` sets a width.

**Code.** Fence it and name the language. A `python` cell gets a Run button on desktop and Android; nothing runs until the reader presses it. Keep lines under about 80 characters.

**Maths.** `$…$` inline, `$$…$$` on its own lines for a display equation, `aligned` for several lines, `\tag{1}` and `\label{…}` with `\eqref{…}` to refer back. Write money as `\$20` so that it is not read as maths.

**Callouts.** A blockquote whose first line names the kind:

```md
> [!warning] This deletes the folder
> Copy anything you want to keep first.

> [!answer]- What happens at zero?
> The curve is flat there, so the next step does not move.
```

Kinds: `note`, `info`, `tip`, `success`, `question`, `answer`, `solution`, `example`, `summary`, `warning`, `danger`, `quote`. `-` after the bracket starts it folded and `+` starts it open; answers and solutions can always be folded. Always write a title that says something. A PDF prints folded callouts open.

**Properties.** YAML between `---` lines at the very top, for tags, status or dates. It is not printed. Add it only if the user's notes already have it or they ask.

**Avoid.** `<details>` (Reze's PDF prints its tags as text; use a folded callout), definition lists written as `Term` then `: meaning`, custom HTML or CSS, and tables used for layout.

## Notes for other apps

`reze-` blocks draw only in Reze. For Obsidian, GitHub or anything else, use Mermaid, SVG or PNG pictures, tables and ordinary headings instead. Reze's own **Markdown ZIP** export does that conversion for a finished note.

`.reze` keeps the Markdown and its pictures in one file; `.md` keeps pictures in an `assets/` folder beside it. Keep whichever the user has.

## Final pass

- Read only the title, headings and first sentences. Does the note still make sense?
- Cut sentences that announce what comes next, repeat a heading or restate the paragraph above.
- Check every link, picture path and number against its source.
- Render it and look for literal `**` or `$`, a table wider than the page, a heading stranded at the bottom of a page, and text that touches a line in a figure.
- Take out drafting traces: "as requested", "here is", source bookkeeping, "TODO" that is yours.
