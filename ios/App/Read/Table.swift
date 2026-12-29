import CoreText
import UIKit

/// A table: columns sized by the shared rule, scrolling sideways only when it
/// is too wide even so. A double tap copies the whole of it as a picture.
final class TableNode: Node {
    let style: ReadStyle
    private let inner: BoxNode
    let content: CGSize

    init(_ rows: [ReadBlock], _ style: ReadStyle, _ width: CGFloat) {
        self.style = style
        let palette = style.palette, size = style.size * 0.94
        let cells = rows.map(tableCells)
        let columns = cells.map(\.count).max() ?? 0
        let texts = cells.enumerated().map { row, line in
            (0..<columns).map { column in
                style.text(line.indices.contains(column) ? Self.trimmed(line[column]) : [], size: size, weight: rows[row].tableHeader ? 700 : 400, inCell: true)
            }
        }
        let measures: [[CGFloat]] = (0..<columns).map { column in
            var word: CGFloat = 0, line: CGFloat = 0, formula: CGFloat = 0
            for row in texts {
                let m = TextBlock.measures(row[column].0)
                word = max(word, m.word + 24)
                line = max(line, m.line + 24)
                row[column].0.enumerateAttribute(.math, in: NSRange(location: 0, length: row[column].0.length)) { slot, _, _ in
                    if let slot = slot as? MathSlot { formula = max(formula, ceil(slot.size.width) + 24) }
                }
            }
            // Formulas never break: a column holding one keeps its whole width.
            return [word, formula > 0 ? word : 0, line]
        }
        let widths = ((Core.json("tableWidths", ["columns": measures, "room": width, "em": size]) as? [Double]) ?? []).map { max(CGFloat($0).rounded(.down), 24) }
        var children: [Node] = [], y: CGFloat = 0, header: CGFloat = 0, rules: [CGFloat] = []
        let full = max(widths.reduce(0, +), widths.isEmpty ? width : 0)
        for (row, line) in texts.enumerated() {
            var x: CGFloat = 0, tall: CGFloat = 0, made: [TextNode] = []
            for (column, (text, slot)) in line.enumerated() where column < widths.count {
                let block = TextBlock(text, width: widths[column] - 24, font: Fonts.font(style.font, size, weight: rows[row].tableHeader ? 700 : 400),
                                      lineHeight: max(size * 1.4, slot > 0 ? slot + 0.12 * size : 0), color: style.ink)
                made.append(TextNode(block, at: CGPoint(x: x + 12, y: y + 8)))
                tall = max(tall, block.size.height + 16)
                x += widths[column]
            }
            children += made
            y += tall
            if rows[row].tableHeader { header = y }
            rules.append(y)
        }
        let shown = max(full, width)
        let band = BoxNode(CGRect(x: 0, y: 0, width: shown, height: header), fill: palette.highest)
        let lines = rules.dropLast().map { BoxNode(CGRect(x: 0, y: $0, width: shown, height: 1), fill: palette.rowLine) }
        content = CGSize(width: full, height: y)
        inner = BoxNode(CGRect(x: 0, y: 0, width: full, height: y), (header > 0 ? [band] : []) + lines + children)
        super.init(CGRect(x: 0, y: 0, width: width, height: y))
    }

    /// Spaces at a cell's edges are the source's, not the cell's.
    private static func trimmed(_ runs: [ReadRun]) -> [ReadRun] {
        guard !runs.isEmpty else { return runs }
        var out = runs
        if out[0].kind == "text" { out[0].text = String(out[0].text.drop { $0 == " " }) }
        let last = out.count - 1
        if out[last].kind == "text" { while out[last].text.hasSuffix(" ") { out[last].text.removeLast() } }
        return out
    }

    override func makeView(_ page: ReadPage) -> UIView {
        let box = TableView(frame: frame)
        box.backgroundColor = style.palette.container.ui
        box.layer.cornerRadius = 16
        box.layer.cornerCurve = .continuous
        box.clipsToBounds = true
        if style.palette.surface == .black { box.layer.borderWidth = 1; box.layer.borderColor = style.palette.outlineVariant.cg }
        box.addSubview(SidewaysNode(CGRect(origin: .zero, size: frame.size), inner).makeView(page))
        box.doubleTapped = { [weak page] in page?.act(.table(self)) }
        return box
    }

    override func texts(_ origin: CGPoint) -> [(TextNode, CGPoint)] { inner.texts(CGPoint(x: origin.x + frame.minX, y: origin.y + frame.minY)) }

    /// The whole table on the page's paper, columns out of sight included.
    func picture() -> UIImage {
        let margin: CGFloat = 16
        let size = CGSize(width: content.width + margin * 2, height: content.height + margin * 2)
        // Sharp, but never past what an app can take from the clipboard.
        let format = UIGraphicsImageRendererFormat()
        format.scale = min(3, (24_000_000 / max(size.width * size.height, 1)).squareRoot(), 8000 / max(size.width, size.height))
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image { made in
            let context = made.cgContext
            style.palette.surface.ui.setFill()
            made.fill(CGRect(origin: .zero, size: size))
            context.translateBy(x: margin, y: margin)
            let edge = UIBezierPath(roundedRect: CGRect(origin: .zero, size: content), cornerRadius: 16)
            context.saveGState()
            edge.addClip()
            style.palette.container.ui.setFill()
            made.fill(CGRect(origin: .zero, size: content))
            Self.draw(inner, context)
            context.restoreGState()
            style.palette.outlineVariant.ui.setStroke()
            edge.lineWidth = 1
            edge.stroke()
        }
    }

    private static func draw(_ node: Node, _ context: CGContext) {
        context.saveGState()
        context.translateBy(x: node.frame.minX, y: node.frame.minY)
        if let box = node as? BoxNode {
            if let fill = box.fill { context.setFillColor(fill.cg); context.fill(CGRect(origin: .zero, size: box.frame.size)) }
            for child in box.children { draw(child, context) }
        } else if let text = node as? TextNode { text.block.draw(in: context) }
        context.restoreGState()
    }
}

final class TableView: UIView {
    var doubleTapped: (() -> Void)?
    override init(frame: CGRect) {
        super.init(frame: frame)
        let twice = UITapGestureRecognizer(target: self, action: #selector(tapped))
        twice.numberOfTapsRequired = 2
        addGestureRecognizer(twice)
    }
    required init?(coder: NSCoder) { fatalError() }
    @objc private func tapped() { doubleTapped?() }
    override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
        get { [UIAccessibilityCustomAction(name: String(localized: "Copy table as image")) { [weak self] _ in self?.doubleTapped?(); return true }] }
        set {}
    }
}
