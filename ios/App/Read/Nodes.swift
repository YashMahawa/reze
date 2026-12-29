import UIKit

/// What a row does when it is touched.
enum ReadAction {
    case link(String)
    case fold(String, open: Bool)
    case details(Int)
    case tick(Int)
    case copy(String)
    case picture(Pictures.Source, ReadStyle, title: String, copied: String?)
    case formula(String, ReadStyle)
    case present(StepDeck, Int, ReadStyle)
    case table(TableNode)
    /// Runs or stops a Python cell; adds a package it lacks, then runs it.
    case run(String, code: String)
    case install(String, String, code: String)
}

/// A laid-out part of a row: made off the main thread, shown by `makeView`.
class Node {
    var frame: CGRect
    init(_ frame: CGRect) { self.frame = frame }
    func makeView(_ page: ReadPage) -> UIView { UIView(frame: frame) }
    func moved(_ x: CGFloat, _ y: CGFloat) -> Self { frame = frame.offsetBy(dx: x, dy: y); return self }
    /// Texts in reading order with their place in the row, for selection and find.
    func texts(_ origin: CGPoint) -> [(TextNode, CGPoint)] { [] }
}

final class TextNode: Node {
    let block: TextBlock
    /// Its words, drawn ahead; `Tiles` looks after it.
    var tile: Tiles.Tile?
    init(_ block: TextBlock, at origin: CGPoint = .zero) { self.block = block; super.init(CGRect(origin: origin, size: block.size)) }
    override func makeView(_ page: ReadPage) -> UIView { TextView(self, page) }
    override func texts(_ origin: CGPoint) -> [(TextNode, CGPoint)] { [(self, CGPoint(x: origin.x + frame.minX, y: origin.y + frame.minY))] }
}

/// A panel with a fill, hairline and corners, holding other nodes.
final class BoxNode: Node {
    var fill: Colour?, stroke: Colour?
    var radius: CGFloat = 0
    var corners: CACornerMask = [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner]
    var children: [Node]
    var action: ReadAction?
    var label: String?
    init(_ frame: CGRect, fill: Colour? = nil, stroke: Colour? = nil, radius: CGFloat = 0, _ children: [Node] = [], action: ReadAction? = nil, label: String? = nil) {
        (self.fill, self.stroke, self.radius, self.children, self.action, self.label) = (fill, stroke, radius, children, action, label)
        super.init(frame)
    }
    override func makeView(_ page: ReadPage) -> UIView {
        let view = BoxView(frame: frame)
        view.backgroundColor = fill?.ui
        view.layer.cornerRadius = radius
        view.layer.cornerCurve = .continuous
        view.layer.maskedCorners = corners
        if radius > 0 { view.clipsToBounds = true }
        if let stroke { view.layer.borderColor = stroke.cg; view.layer.borderWidth = 1 }
        for child in children { view.addSubview(child.makeView(page)) }
        if let action {
            view.tap = { [weak page] in page?.act(action) }
            view.isAccessibilityElement = true
            view.accessibilityTraits = .button
            view.accessibilityLabel = label
        }
        return view
    }
    override func texts(_ origin: CGPoint) -> [(TextNode, CGPoint)] {
        children.flatMap { $0.texts(CGPoint(x: origin.x + frame.minX, y: origin.y + frame.minY)) }
    }
}

final class BoxView: UIView {
    var tap: (() -> Void)? { didSet { if tap != nil, gestureRecognizers?.isEmpty ?? true { addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped))) } } }
    @objc private func tapped() { tap?() }
    override func accessibilityActivate() -> Bool { tap?(); return tap != nil }
}

/// Wide content that scrolls sideways, fading where there is more.
final class SidewaysNode: Node {
    let content: Node
    init(_ frame: CGRect, _ content: Node) { self.content = content; super.init(frame) }
    override func makeView(_ page: ReadPage) -> UIView {
        guard content.frame.maxX > frame.width + 2 else {
            let plain = UIView(frame: frame)
            plain.addSubview(content.makeView(page))
            return plain
        }
        return SidewaysView(frame: frame, content: content.makeView(page), size: CGSize(width: content.frame.maxX, height: frame.height), ground: page.content)
    }
    override func texts(_ origin: CGPoint) -> [(TextNode, CGPoint)] { content.texts(CGPoint(x: origin.x + frame.minX, y: origin.y + frame.minY)) }
}

/// A scroller inside the page that keeps its sideways swipes: over words, where the
/// selection would take the touch, and from the gestures that go back or open the sidebar.
class HeldScroll: UIScrollView, UIGestureRecognizerDelegate {
    weak var ground: UIView?
    override func didMoveToWindow() {
        super.didMoveToWindow()
        // In Read the whole page listens for it, as the selection lies over the words; only touches
        // in its own box count. Live has no such cover, and its cards stand in the text itself.
        let holder = window != nil ? ground.flatMap { isDescendant(of: $0) ? $0 : nil } ?? self : self
        if panGestureRecognizer.view !== holder { holder.addGestureRecognizer(panGestureRecognizer) }
    }
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        gesture !== panGestureRecognizer || window != nil && bounds.contains(touch.location(in: self))
    }
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        gesture === panGestureRecognizer && contentSize.width > bounds.width + 1 && other is UIPanGestureRecognizer && !(other.view is UIScrollView)
            && !(other is UIScreenEdgePanGestureRecognizer) && !(ground.map { other.view?.isDescendant(of: $0) ?? false } ?? false)
    }
}

final class SidewaysView: HeldScroll, UIScrollViewDelegate {
    private let shade = CAGradientLayer()
    private var stretch: Stretch?
    init(frame: CGRect, content: UIView, size: CGSize, ground: UIView) {
        super.init(frame: frame)
        self.ground = ground
        stretch = Stretch(self, sideways: true)
        addSubview(content)
        contentSize = size
        showsHorizontalScrollIndicator = false
        alwaysBounceVertical = false
        contentInsetAdjustmentBehavior = .never
        delegate = self
        shade.startPoint = CGPoint(x: 0, y: 0.5)
        shade.endPoint = CGPoint(x: 1, y: 0.5)
        layer.mask = shade
        fade()
    }
    required init?(coder: NSCoder) { fatalError() }
    func scrollViewDidScroll(_ scrollView: UIScrollView) { fade() }
    private func fade() {
        let edge = Double(min(28, bounds.width / 4) / max(bounds.width, 1))
        let back = contentOffset.x > 1, forward = contentOffset.x < contentSize.width - bounds.width - 1
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        // Not `frame`: the stretch may have it transformed.
        shade.bounds.size = bounds.size
        shade.position = CGPoint(x: bounds.midX, y: bounds.midY)
        shade.colors = [UIColor.black.withAlphaComponent(back ? 0 : 1), .black, .black, UIColor.black.withAlphaComponent(forward ? 0 : 1)].map(\.cgColor)
        shade.locations = [0, NSNumber(value: edge), NSNumber(value: 1 - edge), 1]
        CATransaction.commit()
    }
}

/// A picture, diagram or drawing, drawn when its row comes near.
final class PictureNode: Node {
    let source: Pictures.Source, style: ReadStyle
    let width: CGFloat, body: CGFloat, radius: CGFloat
    let action: ReadAction?
    let label: String
    init(_ frame: CGRect, _ source: Pictures.Source, _ style: ReadStyle, width: CGFloat, body: CGFloat, radius: CGFloat, action: ReadAction?, label: String) {
        (self.source, self.style, self.width, self.body, self.radius, self.action, self.label) = (source, style, width, body, radius, action, label)
        super.init(frame)
    }
    override func makeView(_ page: ReadPage) -> UIView { PictureView(self, page) }
}

final class PictureView: UIImageView, Magnified {
    /// Find's words in the drawing, as parts of its size.
    var marks: [CGRect] = [] {
        didSet {
            guard marks != oldValue else { return }
            layer.sublayers?.filter { $0.name == "mark" }.forEach { $0.removeFromSuperlayer() }
            for part in marks {
                let mark = CALayer()
                mark.name = "mark"
                mark.frame = CGRect(x: part.minX * bounds.width, y: part.minY * bounds.height, width: part.width * bounds.width, height: part.height * bounds.height).insetBy(dx: -2, dy: -1)
                mark.cornerRadius = 3
                mark.backgroundColor = node.style.palette.find.cg
                layer.addSublayer(mark)
            }
        }
    }
    private weak var page: ReadPage?
    let node: PictureNode
    init(_ node: PictureNode, _ page: ReadPage) {
        self.node = node
        self.page = page
        super.init(frame: node.frame)
        contentMode = .scaleToFill
        clipsToBounds = true
        layer.cornerRadius = node.radius
        layer.cornerCurve = .continuous
        layer.minificationFilter = .trilinear
        isAccessibilityElement = true
        accessibilityLabel = node.label
        accessibilityTraits = .image
        if node.action != nil {
            isUserInteractionEnabled = true
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        }
        let key = Pictures.key(node.source, node.style, width: node.width, body: node.body)
        if let ready = Pictures.cached(key) { image = UIImage(cgImage: ready.image); magnify(page); return }
        ReadPage.drawing.async { [weak self] in
            let made = Pictures.load(node.source, node.style, width: node.width, body: node.body)
            DispatchQueue.main.async { if let made, let self, self.moving == nil { self.image = UIImage(cgImage: made.image); if let page = self.page { self.magnify(page) } } }
        }
    }
    private var moving: Moving?, looked = false
    /// A GIF plays while its row is on the page.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil else { moving?.stop(); return }
        guard Moving.allowed, case .file(let asset) = node.source, !asset.isSvg else { return }
        if let moving { return moving.play(in: self) }
        guard !looked else { return }
        looked = true
        let side = max(bounds.width, bounds.height) * node.style.display, style = node.style
        ReadPage.drawing.async { [weak self] in
            guard let data = asset.data(), let found = Moving(data, pixels: side, mode: style.imageMode, style: style) else { return }
            DispatchQueue.main.async {
                guard let self else { return }
                self.moving = found
                if self.window != nil { found.play(in: self) }
            }
        }
    }
    private var shown: CGFloat = 0
    func magnify(_ page: ReadPage) {
        // The next frame would only undo it.
        guard moving == nil else { return }
        var style = node.style
        style.display = pixels(page)
        guard style.display != shown, shown > 0 || style.display > node.style.display else { return }
        shown = style.display
        let node = node
        ReadPage.drawing.async { [weak self] in
            guard DispatchQueue.main.sync(execute: { self?.shown == style.display }) else { return }
            let made = Pictures.load(node.source, style, width: node.width, body: node.body)
            DispatchQueue.main.async { if let made, let self, self.shown == style.display, self.moving == nil { self.image = UIImage(cgImage: made.image) } }
        }
    }
    required init?(coder: NSCoder) { fatalError() }
    @objc private func tapped() { if let action = node.action { page?.act(action) } }
}

/// An SF Symbol in the note's colours.
final class SymbolNode: Node {
    let name: String, colour: Colour, points: CGFloat, weight: UIImage.SymbolWeight
    init(_ name: String, _ colour: Colour, _ points: CGFloat, centre: CGPoint, weight: UIImage.SymbolWeight = .medium) {
        (self.name, self.colour, self.points, self.weight) = (name, colour, points, weight)
        super.init(CGRect(x: centre.x - points, y: centre.y - points, width: points * 2, height: points * 2))
    }
    override func makeView(_ page: ReadPage) -> UIView {
        let view = UIImageView(image: UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: points, weight: weight)))
        view.tintColor = colour.ui
        view.contentMode = .center
        view.frame = frame
        return view
    }
}

/// A task's box: the shared shape, drawn the same on every platform.
final class TaskNode: Node {
    let checked: Bool, em: CGFloat, accent: Colour, onAccent: Colour, action: ReadAction?, label: String
    static func side(_ em: CGFloat) -> CGFloat { 0.92 * em }
    static func column(_ em: CGFloat) -> CGFloat { side(em) + 0.5 * em }
    init(_ checked: Bool, _ em: CGFloat, baseline: CGPoint, accent: Colour, onAccent: Colour, action: ReadAction?, label: String) {
        (self.checked, self.em, self.accent, self.onAccent, self.action, self.label) = (checked, em, accent, onAccent, action, label)
        let s = Self.side(em)
        super.init(CGRect(x: baseline.x, y: baseline.y - 0.36 * em - s / 2, width: s, height: s))
    }
    override func makeView(_ page: ReadPage) -> UIView { TaskView(self, page) }
}

final class TaskView: UIView, Magnified {
    private let node: TaskNode
    private weak var page: ReadPage?
    init(_ node: TaskNode, _ page: ReadPage) {
        self.node = node
        self.page = page
        super.init(frame: node.frame)
        isOpaque = false
        isAccessibilityElement = true
        accessibilityLabel = node.label
        accessibilityTraits = node.checked ? [.button, .selected] : .button
        if node.action != nil { addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped))) }
    }
    required init?(coder: NSCoder) { fatalError() }
    @objc private func tapped() { if let action = node.action { page?.act(action) } }
    func magnify(_ page: ReadPage) { contentScaleFactor = pixels(page); setNeedsDisplay() }
    // The box is small; a finger is not.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { node.action != nil && bounds.insetBy(dx: -14, dy: -12).contains(point) }
    override func draw(_ rect: CGRect) { Self.paint(node, bounds) }
    static func paint(_ node: TaskNode, _ bounds: CGRect) {
        let s = bounds.width, radius = 0.22 * s
        if node.checked {
            node.accent.ui.setFill()
            UIBezierPath(roundedRect: bounds, cornerRadius: radius).fill()
            let check = UIBezierPath()
            check.move(to: CGPoint(x: 0.26 * s, y: 0.53 * s))
            check.addLine(to: CGPoint(x: 0.43 * s, y: 0.70 * s))
            check.addLine(to: CGPoint(x: 0.76 * s, y: 0.33 * s))
            check.lineWidth = 0.13 * s
            check.lineCapStyle = .round
            check.lineJoinStyle = .round
            node.onAccent.ui.setStroke()
            check.stroke()
        } else {
            let w = max(1.5, 0.09 * s)
            let box = UIBezierPath(roundedRect: bounds.insetBy(dx: w / 2, dy: w / 2), cornerRadius: max(0, radius - w / 2))
            box.lineWidth = w
            node.accent.ui.setStroke()
            box.stroke()
        }
    }
}

/// A view made on the spot, for the parts that move: charts, decks, cells' output.
final class LiveNode: Node {
    let make: (ReadPage) -> UIView
    init(_ frame: CGRect, _ make: @escaping (ReadPage) -> UIView) { self.make = make; super.init(frame) }
    override func makeView(_ page: ReadPage) -> UIView { let view = make(page); view.frame = frame; return view }
}

/// A round or square button with a symbol.
/// A small wheel that turns while something is waited for.
final class SpinnerNode: Node {
    let colour: Colour
    init(_ colour: Colour, at place: CGPoint) { self.colour = colour; super.init(CGRect(x: place.x, y: place.y, width: 20, height: 20)) }
    override func makeView(_ page: ReadPage) -> UIView {
        let view = UIActivityIndicatorView(style: .medium)
        view.color = colour.ui
        view.frame = frame
        view.startAnimating()
        return view
    }
}

final class ButtonNode: Node {
    let symbol: String, colour: Colour, points: CGFloat, label: String, action: ReadAction
    init(_ frame: CGRect, _ symbol: String, _ colour: Colour, _ points: CGFloat, label: String, _ action: ReadAction) {
        (self.symbol, self.colour, self.points, self.label, self.action) = (symbol, colour, points, label, action)
        super.init(frame)
    }
    override func makeView(_ page: ReadPage) -> UIView {
        let button = UIButton(type: .system, primaryAction: UIAction { [weak page, action] _ in page?.act(action) })
        button.setImage(UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: points, weight: .medium)), for: .normal)
        button.tintColor = colour.ui
        button.accessibilityLabel = label
        button.frame = frame
        return button
    }
}

/// What draws itself again at a magnified page's own pixels, as print would.
protocol Magnified: UIView { func magnify(_ page: ReadPage) }
extension UIView {
    /// Pixels for a point at this zoom, held back where the view would take too much memory.
    func pixels(_ page: ReadPage) -> CGFloat { max(page.style?.display ?? 3, min(page.sharpness, (16_000_000 / max(bounds.width * bounds.height, 1)).squareRoot())) }
}

/// Draws one text of the page.
final class TextView: UIView, Magnified {
    let node: TextNode
    private weak var page: ReadPage?
    /// Find's marks and the selection, drawn under the words.
    var marks: [(CGRect, Colour)] = [] { didSet { setNeedsDisplay() } }

    init(_ node: TextNode, _ page: ReadPage) {
        self.node = node
        self.page = page
        // Room for what stands past its box: italics, tall formulas, washes.
        super.init(frame: node.frame.insetBy(dx: -4, dy: -4))
        isOpaque = false
        contentMode = .redraw
        (layer as? TileLayer)?.tile = { [unowned self] in tile }
        (layer as? TileLayer)?.later = { [unowned self] in later() }
        magnify(page)
        isAccessibilityElement = true
        accessibilityLabel = node.block.text.string
        page.shown(self)
    }
    required init?(coder: NSCoder) { fatalError() }

    override class var layerClass: AnyClass { TileLayer.self }
    private var sharp: [String: Core.Drawn] = [:], large: Tiles.Tile?, made: CGFloat = 1
    /// The words as they stand, when nothing is marked in them.
    private var tile: Tiles.Tile? {
        guard marks.isEmpty else { return nil }
        let ready = large ?? Tiles.ready(node) ?? own
        return ready?.scale == contentScaleFactor ? ready : nil
    }
    private var own: Tiles.Tile?, drawing = false, plain = false
    /// Out of sight, the words can wait for a tile rather than hold up the scroll.
    private func later() -> Bool {
        guard marks.isEmpty, made == 1, !plain, let window, !convert(bounds, to: nil).insetBy(dx: 0, dy: -40).intersects(window.bounds) else { return false }
        guard !drawing else { return true }
        drawing = true
        let node = node, scale = contentScaleFactor
        ReadPage.drawing.async { [weak self] in
            var tile = Tiles.ready(node)
            if tile?.scale != scale { tile = Tiles.draw(node.block, scale, sharp: [:]) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.drawing = false
                self.own = tile
                // Without a tile it draws itself the usual way.
                self.plain = tile == nil
                self.setNeedsDisplay()
            }
        }
        return true
    }
    func magnify(_ page: ReadPage) {
        guard let display = page.style?.display else { return }
        let wanted = pixels(page), zoom = wanted / display
        if made == 1, contentScaleFactor != display { contentScaleFactor = display; setNeedsDisplay() }
        guard zoom != made else { return }
        made = zoom
        guard zoom > 1 else { (sharp, large) = ([:], nil); contentScaleFactor = display; setNeedsDisplay(); return }
        let block = node.block
        ReadPage.drawing.async { [weak self] in
            // Several pinches may follow each other: only the last one counts.
            guard DispatchQueue.main.sync(execute: { self?.made == zoom }) else { return }
            let formulas = block.formulas, set = formulas.isEmpty ? [:] : Formulas.magnified(formulas, zoom)
            let tile = Tiles.draw(block, wanted, sharp: set)
            DispatchQueue.main.async {
                guard let self, self.made == zoom else { return }
                (self.sharp, self.large) = (set, tile)
                self.contentScaleFactor = wanted
                self.setNeedsDisplay()
            }
        }
    }
    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        context.translateBy(x: 4, y: 4)
        node.block.draw(in: context, clip: rect.offsetBy(dx: -4, dy: -4), sharp: sharp) {
            for (box, colour) in marks { context.setFillColor(colour.cg); context.addPath(CGPath(roundedRect: box, cornerWidth: 3, cornerHeight: 3, transform: nil)); context.fillPath() }
        }
    }
    func inText(_ point: CGPoint) -> CGPoint { CGPoint(x: point.x - 4, y: point.y - 4) }
}
