import UIKit

/// The page a note is read on: rows laid out off the main thread, and views
/// only for those near the screen.
class ReadPage: UIView, UIScrollViewDelegate {
    static let drawing = DispatchQueue(label: "reze.pictures", qos: .userInitiated, attributes: .concurrent)
    private static let laying = DispatchQueue(label: "reze.layout", qos: .userInitiated)

    let scroll = UIScrollView()
    let content = UIView()

    // What the page asks of the app.
    var onLink: (String) -> Void = { _ in }
    var onTick: ((Int) -> Void)?
    var onMessage: (String) -> Void = { _ in }
    /// The place at the top of the page (UTF-16 in the note), as it scrolls.
    var onPlace: (Int) -> Void = { _ in }
    /// Points scrolled since the last call, and whether the page is at its top.
    var onScroll: (CGFloat, Bool) -> Void = { _, _ in }
    var onTap: () -> Void = {}
    /// What a held link shows.
    var onPeek: ((String) -> LinkPeek)?
    /// A zoomed page moves only up and down.
    var centred = true { didSet { if centred != oldValue { centre() } } }
    /// The row tapped, by its place in the note.
    var onRow: ((Int) -> Void)?
    var onReady: () -> Void = {}

    fileprivate(set) var style: ReadStyle?
    fileprivate(set) var folds: [String: Int] = [:]
    /// Python cells run here, and what they gave.
    var canRun = false
    private var cells: [String: PythonCell] = [:]
    private var markdown = ""
    private var blocks: [ReadBlock] = []
    private var sections: [String] = []
    private var repeats: [Int: Int] = [:]
    private var properties: [NoteProperty]?
    private var widthPercent: CGFloat = 90

    /// One laid-out row and where it stands.
    struct Placed { let row: Row; let top: CGFloat; var bottom: CGFloat { top + row.height } }
    private(set) var placed: [Placed] = []
    private var cardHeight: CGFloat = 0
    private var card: [Node] = []
    private var views: [Int: (view: UIView, nodes: ObjectIdentifier?)] = [:]
    private var turn = 0
    /// Counts the texts read, apart from the layouts of them.
    private var reading = 0
    private var laidWidth: CGFloat = 0
    private var complete = false
    private var wantedPlace: Int?
    private var side: CGFloat = 12
    /// Find's pattern, its matches down the page, and the one gone to.
    private var pattern: FindPattern?
    private(set) var hits: [ReadHit] = []
    private(set) var hit = 0
    var onHits: (Int, Int) -> Void = { _, _ in }
    /// Folds opened to show a match, until Find closes.
    private var opened: [String: Int] = [:]
    private var finding = 0
    private var dressed: Set<Int> = []
    lazy var selection = ReadSelection(self)
    private(set) var sharpness: CGFloat = 3
    private var lastOffset: CGFloat = 0
    private var stretch: Stretch?

    override init(frame: CGRect) {
        super.init(frame: frame)
        scroll.delegate = self
        scroll.alwaysBounceVertical = true
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.maximumZoomScale = 4
        scroll.minimumZoomScale = 1
        scroll.keyboardDismissMode = .interactive
        scroll.topEdgeEffect.style = .soft
        scroll.bottomEdgeEffect.style = .soft
        addSubview(scroll)
        stretch = Stretch(scroll)
        scroll.addSubview(content)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        tap.delegate = self
        content.addGestureRecognizer(tap)
        content.addSubview(selection)
        content.addInteraction(UIContextMenuInteraction(delegate: self))
        NotificationCenter.default.addObserver(self, selector: #selector(pictureCame), name: .webPicture, object: nil)
    }
    required init?(coder: NSCoder) { fatalError() }

    /// Room under the app's bars.
    var insets: UIEdgeInsets = .zero {
        didSet {
            guard insets != oldValue else { return }
            let atTop = scroll.contentOffset.y <= -oldValue.top + 1
            scroll.contentInset = UIEdgeInsets(top: insets.top, left: 0, bottom: insets.bottom, right: 0)
            scroll.verticalScrollIndicatorInsets = scroll.contentInset
            if atTop { scroll.contentOffset.y = -insets.top }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard scroll.frame != bounds else { return }
        let place = topPlace()
        scroll.frame = bounds
        if bounds.width != laidWidth, style != nil { lay(at: place) } else { showRows() }
    }

    // MARK: Content

    func show(_ markdown: String, style: ReadStyle, widthPercent: CGFloat, at place: Int?, folds: [String: Int]) {
        let changed = markdown != self.markdown || blocks.isEmpty
        self.widthPercent = widthPercent
        self.folds = folds
        self.style = style
        backgroundColor = .clear
        scroll.indicatorStyle = style.palette.dark ? .white : .black
        sharpness = style.display
        let from = place ?? (placed.isEmpty ? 0 : topPlace())
        self.markdown = markdown
        guard changed else { return lay(at: from) }
        reading += 1
        let now = reading
        Self.laying.async { [weak self] in
            let blocks = (try? ReadBlock.parse(markdown)) ?? []
            let repeats = repeatedBlocks(blocks), properties = NoteProperty.read(markdown)
            var seen: [String: Int] = [:]
            let sections = blocks.filter { $0.details != nil }.map { block -> String in
                seen[block.plainText, default: 0] += 1
                return "details/\(seen[block.plainText]!)/\(block.plainText)"
            }
            DispatchQueue.main.async {
                guard let self, self.reading == now else { return }
                (self.blocks, self.repeats, self.properties, self.sections) = (blocks, repeats, properties, sections)
                self.lay(at: from)
            }
        }
    }

    /// The margin either side of the text at a page's width.
    static func side(_ width: CGFloat, _ percent: CGFloat) -> CGFloat {
        let column = min(max(min(width - 24, min(width, 720) * min(max(percent, 50), 150) / 100), min(200, width)), width)
        return max((width - column) / 2, 12)
    }

    /// Lays the page out again, keeping `place` at the top. `changed` names the
    /// folds that turned, so rows without them are used as they are.
    private func lay(at place: Int?, changed: Set<String>? = nil) {
        guard var style, bounds.width > 0, !blocks.isEmpty || markdown.isEmpty else { return }
        turn += 1
        let now = turn
        laidWidth = bounds.width
        side = Self.side(bounds.width, widthPercent)
        let width = bounds.width - side * 2, screen = bounds.height
        style.folds = folds.merging(opened) { $1 }
        style.repeats = repeats
        style.canTick = onTick != nil
        style.canRun = canRun
        style.cells = cells
        style.pictureMaxHeight = max((screen - insets.top) * 0.92, 200)
        let flipped = Set(sections.indices.filter { folds[sections[$0]] == 1 })
        let old = changed == nil ? [:] : Dictionary(placed.map { ($0.row.item.source, $0.row) }) { a, _ in a }
        let blocks = blocks, repeats = repeats, properties = properties
        let target = place ?? 0
        complete = false
        Self.laying.async { [weak self] in
            let items = ReadItem.group(foldDetails(blocks, flipped: flipped))
            let layout = Layout(style: style, width: width)
            var card: ([Node], CGFloat) = ([], 0)
            if let properties {
                card = layout.properties(properties)
                // The card's own margin collapses with the first block's.
                card.1 += max(max(1.65 * max(13, 0.86 * style.size), items.first.map { Spacing.margins($0, style.size).above } ?? 0) - 16, 0)
            }
            var rows: [Row] = [], tops: CGFloat = card.1, index = 0, sent = false
            func deliver(_ done: Bool) {
                let batch = rows
                DispatchQueue.main.async { self?.took(batch, card: card, done: done, turn: now, place: place, animated: changed != nil) }
                sent = true
            }
            var pastTarget: CGFloat = 0
            while index < items.count {
                if self?.turnNow != now { return }
                let next = min(index + (sent ? 120 : 24), items.count)
                let part = Array(items[index..<next])
                if changed == nil {
                    rows += layout.rows(part, after: index > 0 ? items[index - 1] : nil)
                } else {
                    for (at, item) in part.enumerated() {
                        let before = index + at > 0 ? items[index + at - 1] : nil
                        if let known = old[item.source], known.item == item, !item.blocks.contains(where: { ($0.kind == "code" || $0.callout != nil) && changed!.contains(foldKey($0, repeats)) }) {
                            rows.append(Row(item: item, nodes: known.nodes, gap: Spacing.gap(before, item, style.size), height: known.height))
                        } else { rows += layout.rows([item], after: before) }
                    }
                }
                for row in rows[index..<next] {
                    tops += row.gap + row.height
                    if row.item.source > target || target == 0 { pastTarget += row.gap + row.height }
                }
                index = next
                // The first screen shows as soon as it is there; the rest follows.
                if index < items.count, pastTarget > screen * 1.5 { deliver(false) }
            }
            deliver(true)
        }
    }

    private let turnLock = NSLock()
    private var turnNow: Int { turnLock.lock(); defer { turnLock.unlock() }; return turn }

    private func took(_ rows: [Row], card: ([Node], CGFloat), done: Bool, turn: Int, place: Int?, animated: Bool) {
        guard turn == self.turn else { return }
        let first = !complete && (placed.count > rows.count || placed.isEmpty || placed.first?.row.nodes.first !== rows.first?.nodes.first || animated || wantedPlace != nil)
        let anchor = place
        let shift = animated ? 0 : nil as CGFloat?
        self.card = card.0
        cardHeight = card.1
        var y = card.1
        placed = rows.map { row in
            y += row.gap
            defer { y += row.height }
            return Placed(row: row, top: y)
        }
        complete = done
        let zoom = scroll.zoomScale
        let height = 18 + y + 64
        content.bounds = CGRect(x: 0, y: 0, width: bounds.width, height: height)
        selection.frame = CGRect(x: side, y: 18, width: bounds.width - side * 2, height: height - 18)
        content.center = CGPoint(x: bounds.width * zoom / 2, y: height * zoom / 2)
        scroll.contentSize = CGSize(width: bounds.width * zoom, height: height * zoom)
        if animated, shift != nil {
            // A fold opens under its header: rows below slide, the page stays.
            UIView.animate(withDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.28, delay: 0, options: [.curveEaseInOut, .allowUserInteraction]) { self.showRows() }
        } else {
            if first || placedOnce == nil {
                for (_, old) in views { old.view.removeFromSuperview() }
                views.removeAll()
                if let anchor { go(to: anchor, animated: false) }
                placedOnce = turn
            }
            showRows()
        }
        if done { onReady(); if pattern != nil { mark(going: false) }; selection.renew() }
        #if DEBUG
        if done, !shownOff, let kind = UserDefaults.standard.string(forKey: "open") { shownOff = true; DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { self.showOff(kind) } }
        #endif
        #if DEBUG
        if done { FrameMeter.start("read", scroll) { [weak self] in guard let self else { return }; self.scrollViewDidEndZooming(self.scroll, with: self.content, atScale: self.scroll.zoomScale) } }
        if done, let zoom = UserDefaults.standard.string(forKey: "zoom").flatMap(Double.init), scroll.zoomScale == 1 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { self.scroll.setZoomScale(zoom, animated: false); self.scrollViewDidEndZooming(self.scroll, with: self.content, atScale: zoom) }
        }
        #endif
        if let wanted = wantedPlace { wantedPlace = nil; go(to: wanted, animated: false) }
    }
    private var placedOnce: Int?
    #if DEBUG
    private var shownOff = false
    /// Screenshots: opens the first picture, equation or deck of the note full screen.
    private func showOff(_ kind: String) {
        func find(_ view: UIView) -> UIView? {
            if kind == "steps", view is StepsView { return view }
            if kind == "picture", view is PictureView { return view }
            for next in view.subviews { if let found = find(next) { return found } }
            return nil
        }
        switch find(content) {
        case let steps as StepsView: act(.present(steps.node.deck, 0, style!))
        case let picture as PictureView: act(.picture(picture.node.source, style!, title: "Picture", copied: nil))
        default: act(.formula("x(t) = a_0 + \\sum_{k=1}^{\\infty} (a_k \\cos k\\omega_0 t + b_k \\sin k\\omega_0 t)", style!))
        }
    }
    #endif

    // MARK: Rows on screen

    private func showRows() {
        guard style != nil else { return }
        let zoom = scroll.zoomScale
        let top = scroll.contentOffset.y / zoom - 18, bottom = top + bounds.height / zoom, spare = bounds.height * 0.6 / zoom
        var wanted: Set<Int> = []
        if !card.isEmpty, top - spare < cardHeight { wanted.insert(-1) }
        // The first row reaching into the window, by halves.
        var low = 0, high = placed.count
        while low < high { let middle = (low + high) / 2; if placed[middle].bottom < top - spare { low = middle + 1 } else { high = middle } }
        while low < placed.count, placed[low].top < bottom + spare { wanted.insert(low); low += 1 }
        defer { if pattern != nil, wanted != dressed { dressed = wanted; redress() } }
        for (index, old) in views where !wanted.contains(index) || old.nodes != identity(index) {
            old.view.removeFromSuperview()
            views[index] = nil
        }
        warm(from: low)
        var ahead = 0
        for index in wanted {
            let nodes = index < 0 ? card : placed[index].row.nodes
            let frame = CGRect(x: side, y: 18 + (index < 0 ? 0 : placed[index].top), width: bounds.width - side * 2, height: index < 0 ? cardHeight : placed[index].row.height)
            if let known = views[index]?.view { if known.frame != frame { known.frame = frame }; continue }
            // Rows still out of sight are made two to a frame, so none is late for several at once.
            if frame.minY > bottom + 18 || frame.maxY < top { ahead += 1; if ahead > 2 { continue } }
            UIView.performWithoutAnimation {
                let view = UIView(frame: frame)
                for node in nodes { view.addSubview(node.makeView(self)) }
                content.insertSubview(view, at: 0)
                if scroll.zoomScale > 1 { magnify(view) }
                views[index] = (view, identity(index))
            }
        }
        if ahead > 2, !more { more = true; DispatchQueue.main.asyncAfter(deadline: .now() + 0.009) { [weak self] in self?.more = false; self?.showRows() } }
    }
    /// Rows out of sight are still to be made.
    private var more = false
    private let tiles = Tiles()
    /// Where `warm` last looked from, and at which rows.
    private var warmed = (at: CGFloat.infinity, turn: -1)
    /// The formulas of the next few screens either way are drawn before a scroll brings them.
    private func warm(from after: Int) {
        let y = scroll.contentOffset.y, tall = max(bounds.height, 1)
        guard warmed.turn != turn || abs(y - warmed.at) > tall / 2 else { return }
        let back = y < warmed.at && warmed.turn == turn
        warmed = (y, turn)
        let far = tall * 4 / scroll.zoomScale
        var rows: [Row] = [], index = after
        if back {
            index = min(after, placed.count) - 1
            let edge = y / scroll.zoomScale - far
            while index >= 0, placed[index].bottom > edge { rows.append(placed[index].row); index -= 1 }
        } else {
            let edge = (y + tall) / scroll.zoomScale + far
            while index < placed.count, placed[index].top < edge { rows.append(placed[index].row); index += 1 }
        }
        // A screen and a half of rows either way stands drawn.
        let near = tall * 1.5 / scroll.zoomScale, top = y / scroll.zoomScale - near, bottom = (y + tall) / scroll.zoomScale + near
        var first = 0, high = placed.count
        while first < high { let middle = (first + high) / 2; if placed[middle].bottom < top { first = middle + 1 } else { high = middle } }
        var close: [Row] = []
        while first < placed.count, placed[first].top < bottom { close.append(placed[first].row); first += 1 }
        if let display = style?.display { tiles.keep(display) { close.flatMap { $0.nodes.flatMap { $0.texts(.zero) }.map(\.0) } } }
        Formulas.warm { rows.flatMap { $0.nodes.flatMap { $0.texts(.zero) }.flatMap { $0.0.block.formulas } } }
    }
    private func identity(_ index: Int) -> ObjectIdentifier? {
        if index < 0 { return card.first.map(ObjectIdentifier.init) }
        return index < placed.count ? placed[index].row.nodes.first.map(ObjectIdentifier.init) : nil
    }

    func shown(_ view: TextView) { dress(view) }

    // MARK: Find

    private func dress(_ view: TextView) {
        guard let style else { return }
        view.marks = hits.enumerated().filter { $0.element.text === view.node }.flatMap { index, hit in
            view.node.block.rects(hit.range).map { ($0, index == self.hit ? style.palette.findCurrent : style.palette.find) }
        }
    }
    /// Marks every match, going to the first from the top of the page on.
    func find(_ pattern: FindPattern?) {
        self.pattern = pattern
        if pattern == nil, !opened.isEmpty { opened = [:]; lay(at: topPlace()) }
        mark(going: true)
    }
    private func mark(going: Bool) {
        finding += 1
        let now = finding, placed = placed
        guard let pattern else { hits = []; hit = 0; redress(); onHits(0, 0); return }
        Self.laying.async { [weak self] in
            var found: [ReadHit] = []
            for (row, place) in placed.enumerated() {
                func look(_ nodes: [(TextNode, CGPoint)], step: Int?) {
                    for (node, origin) in nodes {
                        for range in node.matches(pattern) {
                            let box = node.block.rects(range).first ?? .zero
                            found.append(ReadHit(row: row, rect: box.offsetBy(dx: origin.x, dy: origin.y), text: node, range: range, step: step))
                        }
                    }
                }
                for node in place.row.nodes {
                    if let deck = node as? StepsNode { for step in 0..<deck.steps { look(deck.texts(step: step), step: step) } } else { look(node.texts(.zero), step: nil) }
                    for case let picture as PictureNode in node.all {
                        for part in DrawingWords.find(picture.source, pattern) {
                            found.append(ReadHit(row: row, rect: node.frame, text: nil, picture: picture))
                            _ = part
                        }
                    }
                }
                // Code and callouts that are folded hold matches too.
                for block in place.row.item.blocks where block.kind == "code" || block.calloutFold != nil {
                    let key = foldKey(block, self?.repeats ?? [:]), shut = self?.isShut(block, key) ?? false
                    guard shut, !["mermaid", "svg", "reze-steps", "reze-tree", "reze-diagram", "reze-chart"].contains(fenceLanguage(block.language)) else { continue }
                    let words = block.callout != nil ? place.row.item.blocks.map(\.plainText).joined(separator: "\n") : block.plainText
                    let already = found.filter { $0.row == row }.count
                    for _ in 0..<max(pattern.matches(words).count - already, 0) { found.append(ReadHit(row: row, rect: .zero, fold: key)) }
                }
            }
            DispatchQueue.main.async {
                guard let self, self.finding == now else { return }
                self.hits = found
                if going {
                    let top = self.topPlace()
                    self.hit = found.firstIndex { placed[$0.row].row.item.source >= top } ?? 0
                } else { self.hit = min(self.hit, max(found.count - 1, 0)) }
                self.onHits(found.count, self.hit)
                self.redress()
                if going, !found.isEmpty { self.show(hit: self.hit) }
            }
        }
    }
    private func isShut(_ block: ReadBlock, _ key: String) -> Bool {
        let value = folds.merging(opened) { $1 }[key]
        return block.kind == "code" ? (value ?? 1) == 1 : value.map { $0 == 0 } ?? (block.calloutFold == "folded")
    }
    private func redress() {
        func visit(_ view: UIView) {
            if let text = view as? TextView { dress(text) }
            if let picture = view as? PictureView { picture.marks = pattern.map { DrawingWords.find(picture.node.source, $0) } ?? [] }
            view.subviews.forEach(visit)
        }
        visit(content)
    }
    func show(hit at: Int) {
        guard hits.indices.contains(at), placed.indices.contains(hits[at].row) else { return }
        hit = at
        let found = hits[at], row = placed[found.row]
        if let fold = found.fold {
            opened[fold] = fold.contains("/code/") ? 0 : 1
            return lay(at: topPlace(), changed: [fold])
        }
        redress()
        let y = (18 + row.top + found.rect.minY) * scroll.zoomScale, high = max(found.rect.height, 20) * scroll.zoomScale
        let top = scroll.contentOffset.y + insets.top + 12, bottom = scroll.contentOffset.y + bounds.height - scroll.contentInset.bottom - 12
        if y < top || y + high > bottom {
            let last = max(scroll.contentSize.height + scroll.contentInset.bottom - bounds.height, -insets.top)
            scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: min(max(y - (bottom - top) * 0.35 - insets.top, -insets.top), last)), animated: !UIAccessibility.isReduceMotionEnabled)
        }
        if let step = found.step {
            func turn(_ view: UIView) { if let deck = view as? StepsView, row.row.nodes.contains(where: { $0 === deck.node }) { deck.turn(to: step, animated: true) } else { view.subviews.forEach(turn) } }
            DispatchQueue.main.async { turn(self.content) }
        }
    }

    // MARK: Places

    /// The place in the note at the top of the page, under the bars.
    func topPlace() -> Int {
        guard scroll.contentOffset.y > -insets.top + 1 else { return 0 }
        let y = (scroll.contentOffset.y + insets.top) / scroll.zoomScale - 18
        var index = 0, high = placed.count
        while index < high { let middle = (index + high) / 2; if placed[middle].bottom <= y { index = middle + 1 } else { high = middle } }
        guard index < placed.count else { return placed.last?.row.item.source ?? 0 }
        let here = placed[index], start = here.row.item.source
        guard start >= 0 else { return 0 }
        let end = placed[(index + 1)...].first { $0.row.item.source >= 0 }?.row.item.source ?? (markdown as NSString).length
        let share = min(max((y - here.top) / max(here.row.height, 1), 0), 0.999)
        return start + Int(CGFloat(max(end - start, 0)) * share)
    }

    /// The place just past the bottom of the screen.
    func bottomPlace() -> Int {
        let y = (scroll.contentOffset.y + bounds.height - insets.bottom) / scroll.zoomScale - 18
        return placed.first { $0.top > y && $0.row.item.source >= 0 }?.row.item.source ?? (markdown as NSString).length
    }

    func go(to place: Int, animated: Bool) {
        guard let index = placed.lastIndex(where: { $0.row.item.source >= 0 && $0.row.item.source <= place }) else {
            if !complete { wantedPlace = place }
            return scroll.setContentOffset(CGPoint(x: 0, y: -insets.top), animated: animated)
        }
        if index == placed.count - 1, !complete { wantedPlace = place; return }
        let here = placed[index], start = here.row.item.source
        let end = placed[(index + 1)...].first { $0.row.item.source >= 0 }?.row.item.source ?? (markdown as NSString).length
        let share = end > start ? CGFloat(min(place - start, end - start)) / CGFloat(end - start) : 0
        var y = (18 + here.top + here.row.height * share) * scroll.zoomScale - insets.top
        if place <= 0 { y = -insets.top }
        let last = max(scroll.contentSize.height + insets.bottom - bounds.height, -insets.top)
        scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: min(max(y, -insets.top), last)), animated: animated && !UIAccessibility.isReduceMotionEnabled)
    }

    // MARK: Scrolling and zoom

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { content }
    private func centre() {
        let middle = max((scroll.contentSize.width - bounds.width) / 2, 0)
        if centred, !scroll.isZooming, abs(scroll.contentOffset.x - middle) > 0.5 { scroll.contentOffset.x = middle }
    }
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        centre()
        showRows()
        let moved = scroll.contentOffset.y - lastOffset
        lastOffset = scroll.contentOffset.y
        let atTop = scroll.contentOffset.y <= -insets.top + 4
        if scroll.isDragging || scroll.isDecelerating || atTop { onScroll(moved, atTop) }
        #if DEBUG
        if FrameMeter.on { onScroll(moved, atTop); onPlace(topPlace()) }
        #endif
        if scroll.isDragging || scroll.isDecelerating { onPlace(topPlace()) }
    }
    func scrollViewDidEndZooming(_ scrollView: UIScrollView, with view: UIView?, atScale scale: CGFloat) {
        centre()
        // Words, formulas and drawings are made again at the new scale, so they stay sharp.
        // Half steps: a small pinch does not draw everything again.
        guard let display = style?.display else { return }
        sharpness = display * max((scale * 2 - 0.05).rounded(.up) / 2, 1)
        showRows()
        magnify(content)
    }
    private func magnify(_ view: UIView) {
        (view as? Magnified)?.magnify(self)
        view.subviews.forEach(magnify)
    }

    // MARK: Actions

    func remember(_ key: String, _ value: Int) { folds[key] = value; onFolds(folds) }
    var onFolds: ([String: Int]) -> Void = { _ in }

    func act(_ action: ReadAction) {
        switch action {
        case .link(let target): onLink(target)
        case .fold(let key, let open):
            // Code keeps 0 for open, a callout 1.
            remember(key, key.contains("/code/") ? (open ? 0 : 1) : (open ? 1 : 0))
            lay(at: topPlace(), changed: [key])
        case .details(let number):
            guard sections.indices.contains(number) else { return }
            remember(sections[number], 1 - (folds[sections[number]] ?? 0))
            lay(at: topPlace(), changed: [])
        case .tick(let place): onTick?(place); UIImpactFeedbackGenerator(style: .light).impactOccurred()
        case .copy(let text): UIPasteboard.general.string = text; onMessage(String(localized: "Copied"))
        case .picture(let source, let style, let title, _): Viewer.picture(source, style, title, from: self)
        case .formula(let tex, let style): Viewer.formula(tex, style, from: self)
        case .present(let deck, let step, let style): front?.present(Presenter(deck, step, style, self), animated: true)
        case .run(let key, let code):
            if cells[key]?.running == true { return Python.shared.stop() }
            run(key, code)
        case .install(let key, let name, let code):
            guard Python.shared.busy == nil else { return }
            cell(key) { $0.installing = name; $0.failed = nil }
            Task { @MainActor [weak self] in
                let good = await Python.shared.work(.install, name)
                self?.cell(key) { $0.installing = nil; $0.failed = good ? nil : Python.shared.outcome?.details }
                if good { self?.run(key, code) }
            }
        case .table(let table):
            UIPasteboard.general.image = table.picture()
            UINotificationFeedbackGenerator().notificationOccurred(.success)
            onMessage(String(localized: "Image copied"))
        }
    }

    private func cell(_ key: String, _ change: (inout PythonCell) -> Void) {
        var next = cells[key] ?? PythonCell()
        change(&next)
        guard next != cells[key] else { return }
        cells[key] = next
        lay(at: topPlace(), changed: [key])
    }
    private func run(_ key: String, _ code: String) {
        cell(key) { $0 = PythonCell(running: true, note: String(localized: "Running…")) }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        Task { @MainActor [weak self] in
            let result = await Python.shared.run(code) { words in self?.cell(key) { if $0.running { $0.note = words } } }
            self?.cell(key) { $0 = PythonCell(result: result) }
        }
    }

    @objc private func tapped(_ tap: UITapGestureRecognizer) {
        if selection.clear() { return }
        if let view = words(at: tap.location(in: content)), let link = view.node.block.link(at: view.inText(tap.location(in: view))) { onLink(link) } else {
            onTap()
            let y = tap.location(in: content).y - 18
            if let onRow, let row = placed.first(where: { $0.top <= y && y <= $0.bottom }) { onRow(row.row.item.source) }
        }
    }

    /// The text under a point of the page.
    func words(at point: CGPoint) -> TextView? {
        for case let row in content.subviews where row !== selection && row.frame.contains(point) {
            var found: TextView?
            func visit(_ view: UIView) {
                guard view.bounds.contains(view.convert(point, from: content)) else { return }
                if let text = view as? TextView { found = text }
                view.subviews.forEach(visit)
            }
            visit(row)
            return found
        }
        return nil
    }

    @objc private func pictureCame() {
        guard style != nil, !placed.isEmpty else { return }
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(again), object: nil)
        perform(#selector(again), with: nil, afterDelay: 0.15)
    }
    @objc private func again() { lay(at: topPlace()) }
}

extension ReadPage: UIGestureRecognizerDelegate {
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        // Only words and bare page: boxes, buttons and pictures take their own taps.
        var view = touch.view
        while let here = view, here !== content {
            if here is UIControl || here is PictureView || here is TaskView || (here as? BoxView)?.tap != nil { return false }
            view = here.superview
        }
        return true
    }
}

/// Answers Read's own cards where they stand in Live: it shows nothing itself.
final class CardPage: ReadPage {
    var onAct: (ReadAction) -> Bool = { _ in false }
    func take(_ style: ReadStyle, _ folds: [String: Int]) { self.style = style; self.folds = folds }
    override func act(_ action: ReadAction) { if !onAct(action) { super.act(action) } }
}
