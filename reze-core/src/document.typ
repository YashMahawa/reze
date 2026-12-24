#set heading(numbering: none)
#set text(fill: rgb("#202020"))
// Manrope's standard ligatures rewrite "(c)" as ©, "->" as → and "--" as a dash.
#set text(ligatures: false)
#show heading: set text(weight: "bold")
// Print hierarchy and whitespace stay distinct even in compact export presets.
#show heading.where(level: 1): set text(size: 1.6em)
#show heading.where(level: 2): set text(size: 1.35em)
#show heading.where(level: 3): set text(size: 1.15em)
#show heading: set block(above: 1.6em, below: .85em)
#show table: set block(above: 1em, below: 1em)
#set list(spacing: auto, indent: 1.25em, body-indent: .5em)
#set enum(spacing: auto, indent: 1.25em, body-indent: .5em)
#show raw: set text(font: "DejaVu Sans Mono", size: .86em)
// KaTeX sets math at 1.21em of the text; Computer Modern's small x-height
// otherwise looks a size smaller than the sans body text.
#show math.equation: set text(size: 1.2em)
// Reserve the full height and depth of inline math on consecutive lines.
#let reze-tall-math-gap = 4.5pt
#show math.equation.where(block: false): set text(top-edge: "bounds", bottom-edge: "bounds")
#show link: set text(fill: reze-link)
#show table.cell.where(y: 0): set text(weight: "bold")
#set page(footer: context align(center, text(size: 8pt, fill: rgb("#686868"), counter(page).display())))
// Print cannot scroll, so wide content wraps or breaks before it shrinks, and
// never shrinks below a readable floor. Content that still cannot fit at the
// floor may overflow into the margin; a metadata note lets the exporter log it.
#let reze-min-math-size = 7pt
#let reze-overflow-note(kind) = [#metadata(kind) <reze-pdf-overflow>]
// Typst breaks inline maths after top-level relations and binary operators.
#let reze-break-ops = "+−-×·÷±∓∗⋅=≠<>≤≥≪≫≈≡∼≃≅∝≔→←↔⇒⇐⇔↦⟶⟹∈∉∋⊂⊃⊆⊇∪∩∧∨⊕⊗∘∖"
// The widest unbreakable run between those operators: the narrowest width
// the formula can wrap to.
#let reze-math-min-width(body, display: true) = {
  // Labelled so a table cell's equation show rule leaves these probes alone.
  let style(items) = [#math.equation(block: false, if display { math.display(items.join()) } else { items.join() })<reze-math-probe>]
  let children = if body.has("children") { body.children } else { (body,) }
  let widest = 0pt
  let run = ()
  for child in children {
    run.push(child)
    if repr(child.func()) == "symbol" and child.text in reze-break-ops {
      widest = calc.max(widest, measure(style(run)).width)
      run = ()
    }
  }
  if run.len() > 0 { widest = calc.max(widest, measure(style(run)).width) }
  widest
}
// The math body of an evaluated formula, with any label metadata beside it.
#let reze-math-parts(body) = {
  if body.func() == math.equation { return (none, body.body) }
  if body.has("children") {
    let equations = body.children.filter(child => child.func() == math.equation)
    if equations.len() == 1 {
      return (body.children.filter(child => child.func() != math.equation).join(), equations.first().body)
    }
  }
  (none, body)
}
// Shrink only as far as the floor; report what still overflows.
// At the floor, `overflow` (default: `body`) is laid out instead, so it can
// start at the margin and run into the right margin only. `math-em` is the
// maths size relative to the current text size (1 inside an equation rule).
#let reze-shrink(body, needed, width, kind, overflow: none, math-em: 1.2) = context {
  let floor = calc.min(1.0, reze-min-math-size / (math-em * text.size))
  if width / needed >= floor {
    let factor = width / needed
    scale(x: factor * 100%, y: factor * 100%, reflow: true, body)
  } else {
    scale(x: floor * 100%, y: floor * 100%, reflow: true, if overflow == none { body } else { overflow })
    reze-overflow-note(kind)
  }
}
// A single show rule handles both line clearance and column fitting. Measuring
// inside a second equation rule would run the first rule again on every probe.
#let reze-inline-equation(equation, width) = context {
  let bounds = measure(equation)
  let height = bounds.height
  let content = if width != none and bounds.width > width and equation.at("label", default: none) != <reze-math-probe> {
    let narrowest = reze-math-min-width(equation.body, display: false)
    if narrowest > width {
      reze-shrink(equation, narrowest, width, "table formula", math-em: 1.0)
    } else { equation }
  } else { equation }
  if height > 1.2em.to-absolute() {
    // A zero-width probe below the baseline exposes the equation's ascent.
    // Adjust the edges directly so the equation still wraps as inline math.
    let probe = box(width: 0pt, height: height, baseline: (at: top))
    let ascent = measure(probe + equation).height - height
    // Tight line spacing leaves almost no leading, so stacked fractions on
    // consecutive lines nearly touched. Widen the edges until the leading
    // plus both edges keep a readable gap at every spacing preset.
    let clearance = .2em.to-absolute() + calc.max(0pt, (reze-tall-math-gap - par.leading.to-absolute()) / 2)
    set text(top-edge: ascent + clearance, bottom-edge: -(height - ascent + clearance))
    content
  } else {
    content
  }
}
#let reze-inline(body, width: none) = {
  show math.equation.where(block: false): it => reze-inline-equation(it, width)
  body
}
// Evaluate the cell (including MiTeX eval calls) before Typst probes column widths.
#let reze-cell(body) = layout(cell => reze-inline(body, width: cell.width))
// A display formula wider than `width`: break it at operators into centred
// display-style lines, and scale only a run that cannot break.
#let reze-wide-math(body, width) = {
  let (_, m) = reze-math-parts(body)
  let lines(alignment) = block(width: 100%, align(alignment, reze-inline(math.equation(block: false, math.display(m)))))
  let narrowest = reze-math-min-width(m)
  if narrowest <= width { lines(center) } else { reze-shrink(lines(center), narrowest, width, "equation", overflow: lines(left)) }
}
#let reze-display-math(body) = layout(size => {
  let eq = math.equation(block: true, body)
  if measure(eq).width <= size.width { eq } else { reze-wide-math(body, size.width) }
})
#let reze-tagged-equation(body, tag) = block(width: 100%, breakable: false, layout(size => {
  let tag-box = text(tag)
  let tag-size = measure(tag-box)
  let gap = 12pt
  let eq = math.equation(block: true, body)
  let eq-size = measure(eq)
  let available = calc.max(40pt, size.width - 2 * (tag-size.width + gap))
  if eq-size.width <= available {
    box(width: size.width, {
      align(center, eq)
      place(right + horizon, tag-box)
    })
  } else {
    let max-eq = calc.max(40pt, size.width - tag-size.width - gap)
    let (labels, _) = reze-math-parts(body)
    grid(
      columns: (1fr, auto),
      column-gutter: gap,
      align: (center + horizon, right + horizon),
      { labels; if eq-size.width <= max-eq { eq } else { reze-wide-math(body, max-eq) } },
      tag-box,
    )
  }
}))
// One synthesized code line. A line wider than the block wraps at spaces and
// punctuation (long tokens anywhere) at full monospace size; continuation
// rows hang under a quiet ↪ in the indent, on the same row pitch.
#let reze-code-line(line, pitch) = layout(size => {
  if measure(line).width <= size.width {
    block(height: pitch, above: 0pt, below: 0pt, line)
  } else {
    let marker = text(fill: luma(150), "↪")
    let indent = measure(marker).width + .4em.to-absolute()
    let cap = measure(text(top-edge: "cap-height", bottom-edge: "baseline", "X")).height
    let body = {
      set par(leading: pitch - cap, hanging-indent: indent, justify: false, linebreaks: "simple")
      set text(top-edge: "cap-height", bottom-edge: "baseline")
      show regex("\S{20,}"): it => it.text.clusters().join(box())
      show regex("[,;+*/=&|.)\]}>-]"): it => it + box()
      line
    }
    let rows = calc.max(1, int(calc.round((measure(block(width: size.width, body)).height - cap) / pitch)) + 1)
    // Markers are positioned on the measured rows, so a line long enough to
    // cross a page break keeps its wrapping but drops them.
    let markers = rows <= 40
    block(width: size.width, above: 0pt, below: 0pt, breakable: not markers, {
      if markers { for row in range(1, rows) { place(top + left, dy: row * pitch, marker) } }
      body
      // Complete the last row's pitch so the next line keeps the rhythm.
      v(pitch - cap)
    })
  }
})
// Highlight each code block once, then lay out synthesized lines individually
// with a fixed 1.2em row pitch and breakable pagination across pages.
#let reze-code(code, lang: none) = context {
  let line-height = 1.2em.to-absolute()
  block(width: 100%, breakable: true, fill: reze-code-fill, inset: 8pt, {
    set par(spacing: 0pt, leading: .3em)
    show raw.where(block: true): it => {
      for line in it.lines { reze-code-line(line, line-height) }
    }
    if code != none {
      raw(code, block: true, lang: lang)
    }
  })
}
// The height a page has for content; pictures never exceed it.
#let reze-room() = page.height - 2 * reze-margin
// A picture's own width on paper. A CSS pixel is .75pt, and a drawing with
// labels is set smaller still when they would print larger than the text
// around it (`info` comes from picture_size.rs, in pixels). Never larger.
#let reze-natural-width(info, bounds) = {
  if info == none { return .75 * bounds.width }
  let (w, h) = (info.w * .75pt, info.h * .75pt)
  // A photo turned by its EXIF orientation.
  if (w > h) != (bounds.width > bounds.height) { (w, h) = (h, w) }
  if info.label == none { return w }
  let body = text.size.to-absolute()
  w * calc.min(1, calc.max(body / (info.label * .75pt), 6.5pt / (info.least * .75pt)))
}
// The smallest labels' print size when the picture is `width` wide.
#let reze-label-size(info, width) = info.least / info.w * width
#let reze-image(src, width: none, zoom: none, format: auto, info: auto, max-height: none) = layout(size => {
  let info = if info == auto { if type(src) == str { reze-pictures.at(src, default: none) } else { none } } else { info }
  let bounds = measure(image(src, format: format))
  let natural = reze-natural-width(info, bounds)
  let aspect = if bounds.height > 0pt { bounds.width / bounds.height } else { 1 }
  let sized = width != none or zoom != none
  let base = if width == none {
    if zoom == none { natural } else if info == none { bounds.width * .75 } else { info.w * .75pt }
  } else if type(width) == ratio {
    size.width * width
  } else {
    width
  }
  let target = calc.min(size.width, if zoom == none { base } else { base * zoom })
  // Tall pictures leave room for text on the page, unless their labels need
  // the whole page to stay readable.
  let room = reze-room()
  let tallest = if sized {
    .94 * room
  } else {
    let usual = if max-height == none { .6 * room } else { calc.min(max-height, .6 * room) }
    if info != none and info.least != none {
      let readable = info.w / info.least * 6pt / aspect
      calc.max(usual, calc.min(readable, .94 * room))
    } else { usual }
  }
  align(center, image(src, format: format, width: calc.min(target, tallest * aspect)))
})
// How many steps go side by side: as many as keep every picture near its own
// size with readable labels. `infos` are the pictures' sizes.
#let reze-step-columns(count, infos, width, gutter, most) = {
  let fits(columns, shrink) = {
    let cell = (width - (columns - 1) * gutter) / columns
    infos.all(info => {
      if info == none { return columns <= 2 }
      let natural = reze-natural-width(info, (width: info.w * 1pt, height: info.h * 1pt))
      let shown = calc.min(natural, cell)
      shown >= shrink * natural and (info.least == none or reze-label-size(info, shown) >= 5.4pt)
    })
  }
  // Four or more steps go three across only where nothing shrinks.
  if count >= 3 and most >= 3 and count != 4 and fits(3, if count == 3 { .6 } else { 1 }) { 3 }
  else if count >= 2 and most >= 2 and fits(2, .55) { 2 }
  else { 1 }
}
// A step deck: rows of steps, each row kept whole on one page.
#let reze-steps(infos, most: 3, ..cells) = layout(size => {
  set text(size: .94em)
  set par(spacing: 4pt, leading: .4em)
  context {
    let gutter = 14pt
    let cells = cells.pos()
    let columns = reze-step-columns(cells.len(), infos, size.width, gutter, most)
    for row in cells.chunks(columns) {
      let body = grid(columns: (1fr,) * columns, column-gutter: gutter, align: top, ..row)
      let height = measure(block(width: size.width, body)).height
      block(width: 100%, breakable: height > .94 * reze-room(), above: 6pt, below: 15pt, body)
    }
  }
})
// A short table moves to the next page whole, so no lone row is carried over.
#let reze-table(body) = layout(size => {
  let height = measure(block(width: size.width, body)).height
  block(width: 100%, breakable: height > .35 * reze-room(), above: 1em, below: 1em, body)
})
// Moves to the next page whole when it is short enough to be worth it.
#let reze-keep(body) = layout(size => {
  let height = measure(block(width: size.width, body)).height
  block(width: 100%, breakable: height > .5 * reze-room(), above: 6pt, below: 8pt, body)
})
