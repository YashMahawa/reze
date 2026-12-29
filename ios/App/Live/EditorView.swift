import SwiftUI
import UIKit
import UniformTypeIdentifiers

extension Notification.Name { static let edited = Notification.Name("reze.edited") }

/// The note being written: Live, which reads as Read does away from the caret,
/// or Source, its plain Markdown in colour. One text view serves both, so the
/// caret and undo stay when the mode changes.
struct EditorView: UIViewRepresentable {
    let note: NoteDocument
    let style: ReadStyle
    let widthPercent: Double
    let insets: UIEdgeInsets
    let writer: Writer
    let actions: Actions
    var source = false

    /// What the editor asks of the note's screen.
    struct Actions {
        var link: (String) -> Void
        var message: (String) -> Void
        var scrolled: (CGFloat, Bool) -> Void
        /// The place at the top, as the reader scrolls.
        var placed: (Int) -> Void = { _ in }
    }

    func makeCoordinator() -> LiveKeeper { LiveKeeper(note, writer) }
    func makeUIView(context: Context) -> LiveTextView { context.coordinator.view }
    func updateUIView(_ view: LiveTextView, context: Context) {
        let keeper = context.coordinator
        keeper.actions = actions
        view.insets = insets
        var style = style
        style.display = view.traitCollection.displayScale > 0 ? view.traitCollection.displayScale : style.display
        keeper.update(style, widthPercent, source: source)
    }
    static func dismantleUIView(_ view: LiveTextView, coordinator: LiveKeeper) { coordinator.writer.writing = false }
}

final class LiveTextView: UITextView {
    let manager = LiveLayoutManager()
    weak var keeper: LiveKeeper?
    /// Where Read's cards stand, over the text.
    let cards = UIView()
    private var laid = CGSize.zero
    private var stretch: Stretch?

    init() {
        let storage = NSTextStorage(), container = NSTextContainer(size: CGSize(width: 300, height: CGFloat.greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        container.widthTracksTextView = true
        storage.addLayoutManager(manager)
        manager.addTextContainer(container)
        super.init(frame: .zero, textContainer: container)
        contentInsetAdjustmentBehavior = .never
        alwaysBounceVertical = true
        stretch = Stretch(self)
        topEdgeEffect.style = .soft
        bottomEdgeEffect.style = .soft
        keyboardDismissMode = .interactive
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        autocapitalizationType = .sentences
        backgroundColor = .clear
        isFindInteractionEnabled = false
        addSubview(cards)
    }
    required init?(coder: NSCoder) { fatalError() }

    var insets: UIEdgeInsets = .zero {
        didSet {
            guard insets != oldValue else { return }
            let atTop = contentOffset.y <= -oldValue.top + 1
            fit()
            if atTop { contentOffset.y = -insets.top }
        }
    }
    var keyboard: CGFloat = 0 { didSet { if keyboard != oldValue { fit() } } }
    private func fit() {
        contentInset = UIEdgeInsets(top: insets.top, left: 0, bottom: max(insets.bottom, keyboard), right: 0)
        verticalScrollIndicatorInsets = contentInset
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if bounds.size != laid { laid = bounds.size; keeper?.resized() }
        keeper?.placeCards()
    }

    // The caret is as tall as its words, not as the room round them.
    override func caretRect(for position: UITextPosition) -> CGRect {
        var box = super.caretRect(for: position)
        let at = min(offset(from: beginningOfDocument, to: position), max(textStorage.length - 1, 0))
        guard textStorage.length > 0 else { return box }
        let string = textStorage.string as NSString
        // At the very end after a line break the caret is on a line of its own.
        if offset(from: beginningOfDocument, to: position) >= textStorage.length, string.character(at: textStorage.length - 1) == 10 { return box }
        guard let place = manager.place(at), let font = textStorage.attribute(.font, at: at, effectiveRange: nil) as? UIFont else { return box }
        let base = place.y + textContainerInset.top
        if abs(base - box.midY) < max(box.height, 60) {
            box.origin.y = base - font.ascender - 1
            box.size.height = font.ascender - font.descender + 2
        }
        return box
    }
    override func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        super.selectionRects(for: range).filter { $0.rect.height > 1 || $0.containsStart || $0.containsEnd }
    }
    override func paste(_ sender: Any?) { if keeper?.pasted() != true { super.paste(sender) } }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), UIPasteboard.general.hasImages, isFirstResponder { return true }
        return super.canPerformAction(action, withSender: sender)
    }
}

/// Runs the editor: builds its look off the main thread and answers its touches.
final class LiveKeeper: NSObject, UITextViewDelegate, UITextDropDelegate, UIEditMenuInteractionDelegate, NSTextStorageDelegate, UIGestureRecognizerDelegate {
    let note: NoteDocument, writer: Writer
    let view = LiveTextView()
    var actions: EditorView.Actions?
    private let page = CardPage()
    private let queue = DispatchQueue(label: "reze.live", qos: .userInteractive)
    private let builder = LiveBuilder()
    private var revision: Int
    private var style: ReadStyle?
    private var percent = 90.0
    private var source = false
    private var shown = ""
    /// Counts passes and edits, so only the newest is taken.
    private var turn = 0, edits = 0
    private var last: LiveBuild?
    private var stale: NSRange?
    private var applying = false
    private var first = true
    private var place: Int
    private var views: [String: UIView] = [:]
    private var pass: DispatchWorkItem?
    private var lastOffset: CGFloat = 0
    /// Where Source's folded lines start.
    private var folded: [Int] = []
    private var grammar: DispatchWorkItem?
    private lazy var menu = UIEditMenuInteraction(delegate: self)
    private var tap: UITapGestureRecognizer!, twice: UITapGestureRecognizer!

    init(_ note: NoteDocument, _ writer: Writer) {
        (self.note, self.writer) = (note, writer)
        revision = note.revision
        place = note.place
        super.init()
        Agent.shared.keeper = self
        view.keeper = self
        view.text = note.text
        view.alpha = 0
        view.delegate = self
        view.textStorage.delegate = self
        view.textDropDelegate = self
        view.pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [UTType.text, .image].map(\.identifier))
        view.addInteraction(menu)
        view.cards.frame = .zero
        page.isHidden = true
        view.addSubview(page)
        page.onLink = { [weak self] in self?.actions?.link($0) }
        page.onMessage = { [weak self] in self?.actions?.message($0) }
        page.onTick = { [weak self] in self?.tick($0) }
        page.onFolds = { [weak self] in self?.note.folds = $0; self?.run() }
        page.onAct = { [weak self] in self?.act($0) ?? false }
        writer.view = view
        writer.keeper = self
        tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
        twice.numberOfTapsRequired = 2
        for gesture in [tap!, twice!] { gesture.delegate = self; view.addGestureRecognizer(gesture) }
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(pictureCame), name: .webPicture, object: nil)
        center.addObserver(self, selector: #selector(editedElsewhere), name: .edited, object: nil)
        center.addObserver(self, selector: #selector(keyboard), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        view.selectedRange = NSRange(location: min(place, (note.text as NSString).length), length: 0)
        #if DEBUG
        let arguments = ProcessInfo.processInfo.arguments
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in if let self { FrameMeter.start("live", self.view) } }
        if arguments.contains("-type") {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { [weak self] in
                guard let self else { return }
                self.view.becomeFirstResponder()
                if let at = arguments.firstIndex(of: "-caret").flatMap({ Int(arguments[$0 + 1]) }) { self.view.selectedRange = NSRange(location: at, length: 0) }
                if let at = arguments.firstIndex(of: "-insert") {
                    for letter in arguments[at + 1] where self.textView(self.view, shouldChangeTextIn: self.view.selectedRange, replacementText: String(letter)) { self.view.insertText(String(letter)) }
                }
            }
        }
        #endif
    }

    // MARK: Passes

    func update(_ style: ReadStyle, _ percent: Double, source: Bool) {
        let settings = AppSettings.shared
        view.spellCheckingType = settings.spellCheck ? .yes : .no
        view.autocorrectionType = settings.spellCheck ? .default : .no
        view.tintColor = style.palette.primary.ui
        view.indicatorStyle = style.palette.dark ? .white : .black
        view.keyboardAppearance = style.palette.dark ? .dark : .light
        view.manager.find = style.palette.find.ui
        view.manager.findNow = style.palette.findCurrent.ui
        view.manager.numbers = source && settings.lineNumbers ? style.palette.muted.alpha(0.75).ui : nil
        view.manager.numberFont = Fonts.ui("mono", max(style.size * 0.87, 12))
        view.manager.foldInk = style.palette.primary.ui
        if grammarOn != settings.grammarCheck { grammarOn = settings.grammarCheck; proofread(after: 0.2) }
        let turned = source != self.source && !first
        if turned { place = topPlace() }
        self.style = style
        self.percent = percent
        self.source = source
        if revision != note.revision {
            revision = note.revision
            sync()
            shown = ""
        }
        let key = "\(source)|\(style.size)|\(style.lineHeight)|\(style.font)|\(style.palette.hashKey)|\(style.imageMode)|\(style.svgMode)|\(style.breakEquations)|\(percent)|\(settings.lineNumbers)|\(settings.webImages)"
        if key != shown {
            shown = key
            resized()
            if turned { returnTo = place }
        }
    }
    /// The note's text was changed outside this editor.
    private func sync() {
        guard view.text != note.text else { return }
        let chosen = view.selectedRange, offset = view.contentOffset
        view.text = note.text
        edits += 1
        last = nil
        view.selectedRange = NSRange(location: min(chosen.location, view.textStorage.length), length: 0)
        view.contentOffset = offset
        proofread(after: 0.7)
    }
    /// The same note is written in another window.
    @objc private func editedElsewhere(_ notification: Notification) {
        guard notification.object as? NoteDocument === note, view.text != note.text, view.markedTextRange == nil else { return }
        sync()
        run()
    }
    private var grammarOn = false
    /// Settings › Writing › Grammar check: the shared core's hints, off the main thread.
    private func proofread(after wait: Double) {
        grammar?.cancel()
        guard grammarOn, view.textStorage.length < 400_000 else { if !view.manager.hints.isEmpty { view.manager.hints = []; redraw() }; return }
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            let text = self.view.text!, edit = self.edits
            self.queue.async {
                let rows = Core.json("grammar", ["markdown": text, "device": Locale.current.language.languageCode?.identifier ?? "en"]) as? [[Any]] ?? []
                let found = rows.compactMap { row -> (range: NSRange, fix: String)? in
                    guard row.count == 3, let start = row[0] as? Int, let end = row[1] as? Int, end > start, let fix = row[2] as? String else { return nil }
                    return (NSRange(location: start, length: end - start), fix)
                }
                DispatchQueue.main.async { if self.edits == edit { self.view.manager.hints = found; self.redraw() } }
            }
        }
        grammar = work
        DispatchQueue.main.asyncAfter(deadline: .now() + wait, execute: work)
    }
    private func redraw() { view.manager.invalidateDisplay(forCharacterRange: NSRange(location: 0, length: view.textStorage.length)); view.setNeedsDisplay() }

    /// A place to bring into sight once the look is built (a match found).
    var reveal: Int?
    private var returnTo: Int?

    func resized() {
        guard let style, view.bounds.width > 0 else { return }
        let edge: CGFloat
        if source {
            let digits = "\(max(view.text.reduce(1) { $1 == "\n" ? $0 + 1 : $0 }, 10))".count
            edge = AppSettings.shared.lineNumbers ? CGFloat(digits) * view.manager.numberFont.pointSize * 0.62 + 34 : 15
        } else { edge = ReadPage.side(view.bounds.width, percent) }
        view.textContainerInset = UIEdgeInsets(top: source ? 8 : 18, left: edge, bottom: 64, right: source ? 15 : edge)
        _ = style
        run()
    }

    /// Builds the look again, after `wait`.
    func run(after wait: Double = 0) {
        pass?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.start() }
        pass = work
        if wait > 0 { DispatchQueue.main.asyncAfter(deadline: .now() + wait, execute: work) } else { DispatchQueue.main.async(execute: work) }
    }
    private func start() {
        guard var style, view.bounds.width > 0 else { return }
        turn += 1
        let now = turn, edit = edits, text = view.text!
        style.folds = note.folds
        style.canTick = true
        style.pictureMaxHeight = max((view.bounds.height - view.insets.top) * 0.92, 200)
        page.take(style, note.folds)
        let width = view.bounds.width - view.textContainerInset.left - view.textContainerInset.right
        let look = LiveLook(style: style, width: width, source: source, caret: view.isFirstResponder ? view.selectedRange : nil, found: view.manager.mark, folded: source ? folded : [])
        let before = last, stale = stale
        queue.async { [weak self, builder] in
            guard let self, self.turnNow == now else { return }
            let made = builder.build(text, look)
            let changes = Self.changes(before, made, stale)
            DispatchQueue.main.async {
                guard self.turn == now, self.edits == edit else { return }
                // Not while a word is being composed: its marks would be lost.
                guard self.view.markedTextRange == nil else { return self.run(after: 0.3) }
                self.take(made, changes)
            }
        }
    }
    private let lock = NSLock()
    private var turnNow: Int { lock.lock(); defer { lock.unlock() }; return turn }

    /// The stretches whose look differs, as whole paragraphs.
    private static func changes(_ old: LiveBuild?, _ new: LiveBuild, _ stale: NSRange?) -> [NSRange] {
        let length = new.text.length, count = new.starts.count
        func range(_ build: LiveBuild, _ at: Int) -> NSRange {
            NSRange(location: build.starts[at], length: (at + 1 < build.starts.count ? build.starts[at + 1] : build.text.length) - build.starts[at])
        }
        guard let old, length > 0 else { return length > 0 ? [NSRange(location: 0, length: length)] : [] }
        func same(_ a: Int, _ b: Int) -> Bool {
            let (x, y) = (range(old, a), range(new, b))
            guard x.length == y.length else { return false }
            return x.length == 0 || old.text.attributedSubstring(from: x).isEqual(to: new.text.attributedSubstring(from: y))
        }
        let shift = old.starts.count - count
        // The first and last lines typed in, with those before and after matched one to one.
        var out: [NSRange] = []
        let from = stale.map { s in new.starts.lastIndex { $0 <= s.location } ?? 0 } ?? count
        for at in 0..<count {
            let mine = range(new, at)
            guard mine.length > 0 else { continue }
            let touched = stale.map { NSIntersectionRange($0, mine).length > 0 || $0.location == NSMaxRange(mine) || $0.location == mine.location } ?? false
            let other = at < from || shift == 0 ? at : at + shift
            if !touched, old.starts.indices.contains(other), same(other, at) { continue }
            if let last = out.last, NSMaxRange(last) == mine.location { out[out.count - 1] = NSUnionRange(last, mine) } else { out.append(mine) }
        }
        return out
    }

    private func take(_ made: LiveBuild, _ changes: [NSRange]) {
        last = made
        stale = nil
        view.manager.starts = made.starts
        if source { folded = made.folded.map { made.starts[$0] }; view.manager.folds = Dictionary(uniqueKeysWithValues: made.regions.keys.map { ($0, !made.folded.contains($0)) }) }
        // The line at the top (or the caret, while it is in sight) stays where it is.
        let caret = view.isFirstResponder ? view.selectedRange.location : nil
        let caretY = caret.flatMap { lineTop($0) }
        let sight = view.contentOffset.y + view.contentInset.top...max(view.contentOffset.y + view.bounds.height - view.contentInset.bottom, view.contentOffset.y + view.contentInset.top)
        let anchor = first ? nil : caretY.map { sight.contains($0) } ?? false ? caret : topPlace()
        let was = anchor.flatMap { lineTop($0) }
        if !changes.isEmpty {
            applying = true
            view.textStorage.beginEditing()
            for range in changes {
                made.text.enumerateAttributes(in: range) { look, part, _ in view.textStorage.setAttributes(look, range: part) }
            }
            view.textStorage.endEditing()
            applying = false
        }
        tidyTyping()
        for (key, old) in views where !made.blocks.contains(where: { $0.key == key }) { old.removeFromSuperview(); views[key] = nil }
        if first {
            first = false
            if place > 0 { go(to: place, animated: false) }
            view.alpha = 1
        } else if let back = returnTo { returnTo = nil; go(to: back, animated: false)
        } else if let was, let anchor, let now = lineTop(anchor), abs(now - was) > 0.5, !view.isDragging { view.contentOffset.y = max(view.contentOffset.y + now - was, -view.contentInset.top) }
        if let at = reveal {
            reveal = nil
            if let y = lineTop(at) {
                let top = view.contentOffset.y + view.contentInset.top, bottom = view.contentOffset.y + view.bounds.height - view.contentInset.bottom
                if y < top + 8 || y + 40 > bottom { go(to: at, animated: true, share: 0.35) }
            }
        }
        view.setNeedsLayout()
        if view.isFirstResponder, !changes.isEmpty { follow() }
        if view.manager.numbers != nil { view.setNeedsDisplay() }
    }
    /// The top of a character's line, in the page.
    private func lineTop(_ index: Int) -> CGFloat? {
        guard view.textStorage.length > 0 else { return nil }
        let at = min(index, view.textStorage.length - 1)
        view.manager.ensureLayout(forCharacterRange: NSRange(location: 0, length: at + 1))
        return view.manager.lineFragmentRect(forGlyphAt: view.manager.glyphIndexForCharacter(at: at), effectiveRange: nil).minY + view.textContainerInset.top
    }
    private func tidyTyping() {
        var look = view.typingAttributes
        for key in [NSAttributedString.Key.hidden, .slot, .target] { look[key] = nil }
        // The empty line after the last one starts at the margin.
        if view.selectedRange.location == view.textStorage.length, view.textStorage.length > 0, (view.textStorage.string as NSString).character(at: view.textStorage.length - 1) == 10 { look[.paragraphStyle] = nil }
        view.typingAttributes = look
    }

    // MARK: Read's cards

    func placeCards() {
        guard let last, !last.blocks.isEmpty, view.textStorage.length == last.text.length else { if last?.blocks.isEmpty ?? true { for (_, old) in views { old.removeFromSuperview() }; views = [:] }; return }
        let spare = view.bounds.height * 0.9, sight = view.bounds
        var ahead = 0
        let visible = view.bounds.insetBy(dx: 0, dy: -spare).offsetBy(dx: 0, dy: -view.textContainerInset.top)
        guard let container = view.manager.textContainers.first else { return }
        let glyphs = view.manager.glyphRange(forBoundingRect: visible, in: container), near = view.manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        warm(near, last)
        var wanted = Set<String>()
        for block in last.blocks where block.range.location <= NSMaxRange(near) && NSMaxRange(block.range) >= near.location {
            guard wanted.insert(block.key).inserted else { continue }
            let line = view.manager.lineFragmentRect(forGlyphAt: view.manager.glyphIndexForCharacter(at: block.range.location), effectiveRange: nil)
            let frame = CGRect(x: view.textContainerInset.left + block.x, y: line.minY + view.textContainerInset.top + block.top, width: block.width, height: block.height)
            if let known = views[block.key] { if known.frame != frame { UIView.performWithoutAnimation { known.frame = frame } }; continue }
            // Those still out of sight are made one to a frame, so none is late for several at once.
            if !frame.intersects(sight) { ahead += 1; if ahead > 1 { continue } }
            UIView.performWithoutAnimation {
                let holder = UIView(frame: frame)
                for node in block.nodes { holder.addSubview(node.makeView(page)) }
                view.addSubview(holder)
                views[block.key] = holder
            }
        }
        for (key, old) in views where !wanted.contains(key) { old.removeFromSuperview(); views[key] = nil }
        if ahead > 1, !more { more = true; DispatchQueue.main.asyncAfter(deadline: .now() + 0.009) { [weak self] in self?.more = false; self?.placeCards() } }
    }
    /// Cards out of sight are still to be made.
    private var more = false
    private let tiles = Tiles()
    private var warmed = NSRange(location: 0, length: 0)
    /// The formulas of the next few screens are drawn before a scroll brings them.
    private func warm(_ near: NSRange, _ last: LiveBuild) {
        guard abs(near.location - warmed.location) > near.length / 4 || warmed.length == 0 else { return }
        let back = near.location < warmed.location, reach = near.length * 2
        warmed = near
        let from = max(back ? near.location - reach : near.location, 0), to = min(NSMaxRange(near) + (back ? 0 : reach), last.text.length)
        guard to > from else { return }
        let edge = near.length / 2, low = near.location - edge, high = NSMaxRange(near) + edge
        if let display = style?.display {
            tiles.keep(display) { last.blocks.filter { $0.range.location <= high && NSMaxRange($0.range) >= low }.flatMap { $0.nodes.flatMap { $0.texts(.zero) }.map(\.0) } }
        }
        Formulas.warm {
            var out: [Formula] = []
            last.text.enumerateAttribute(.slot, in: NSRange(location: from, length: to - from)) { value, _, _ in if let formula = (value as? LiveSlot)?.formula { out.append(formula) } }
            for block in last.blocks where block.range.location <= to && NSMaxRange(block.range) >= from {
                out += block.nodes.flatMap { $0.texts(.zero) }.flatMap { $0.0.block.formulas }
            }
            return out
        }
    }
    private func block(at point: CGPoint) -> LiveBlock? {
        views.first { $0.value.frame.contains(point) }.flatMap { key, _ in last?.blocks.first { $0.key == key } }
    }

    private func act(_ action: ReadAction) -> Bool {
        switch action {
        case .fold(let key, let open): fold(key, key.contains("/code/") ? (open ? 0 : 1) : (open ? 1 : 0))
        case .details(let number):
            guard let name = last?.sections, name.indices.contains(number) else { return true }
            fold(name[number], 1 - (note.folds[name[number]] ?? 0))
        default: return false
        }
        return true
    }
    private func fold(_ key: String, _ value: Int) { note.folds[key] = value; run() }

    /// Ticks the task whose line holds `place`, so that undo takes it back.
    func tick(_ place: Int) {
        let all = view.text as NSString
        guard place <= all.length else { return }
        let range = all.lineRange(for: NSRange(location: place, length: 0)), line = all.substring(with: range).trimmingCharacters(in: .newlines)
        guard let next = Core.edit("task", ["line": line]) as? String, next != line else { return }
        let chosen = view.selectedRange
        writer.replace(NSRange(location: range.location, length: (line as NSString).length), next)
        view.selectedRange = chosen
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    // MARK: Touches

    private enum Hit { case fold(String, Bool), task(Int), link(String), lines(Int), hint(Int) }
    private func hit(_ point: CGPoint) -> Hit? {
        guard view.textStorage.length > 0, let container = view.manager.textContainers.first else { return nil }
        if source, point.x < view.textContainerInset.left {
            guard !view.manager.folds.isEmpty, let last else { return nil }
            let at = view.manager.characterIndexForGlyph(at: view.manager.glyphIndex(for: CGPoint(x: 1, y: point.y - view.textContainerInset.top), in: container))
            let line = (last.starts.firstIndex { $0 > at } ?? last.starts.count) - 1
            return view.manager.folds[line] == nil ? nil : .lines(line)
        }
        if view.isFirstResponder, !view.manager.hints.isEmpty {
            let glyph = view.manager.glyphIndex(for: CGPoint(x: point.x - view.textContainerInset.left, y: point.y - view.textContainerInset.top), in: container)
            let at = view.manager.characterIndexForGlyph(at: glyph)
            if let hint = view.manager.hints.firstIndex(where: { NSLocationInRange(at, $0.range) }),
               view.manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).insetBy(dx: -4, dy: -4).contains(CGPoint(x: point.x - view.textContainerInset.left, y: point.y - view.textContainerInset.top)) { return .hint(hint) }
        }
        guard !source else { return nil }
        let inside = CGPoint(x: point.x - view.textContainerInset.left, y: point.y - view.textContainerInset.top)
        let glyph = view.manager.glyphIndex(for: inside, in: container)
        let line = view.manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        guard line.insetBy(dx: -40, dy: 0).contains(inside) else { return nil }
        let at = min(view.manager.characterIndexForGlyph(at: glyph), view.textStorage.length - 1), string = view.textStorage.string as NSString
        let paragraph = string.lineRange(for: NSRange(location: at, length: 0))
        if !view.isFirstResponder || inside.x > line.maxX - 48, let card = view.textStorage.attribute(.card, at: at, effectiveRange: nil) as? LiveCard, let fold = card.fold {
            let before = paragraph.location > 0 ? view.textStorage.attribute(.card, at: paragraph.location - 1, effectiveRange: nil) as? LiveCard : nil
            if before != card { return .fold(fold.key, !fold.open) }
        }
        var task: Int?
        view.textStorage.enumerateAttribute(.slot, in: paragraph) { value, part, stop in
            guard let slot = value as? LiveSlot, slot.task, let place = view.manager.place(part.location) else { return }
            if inside.x > place.x - 14, inside.x < place.x + slot.width + 4, inside.y < line.maxY { task = part.location }
            stop.pointee = true
        }
        if let task { return .task(task) }
        guard !view.isFirstResponder, view.manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).insetBy(dx: -6, dy: 0).contains(inside),
              let target = target(at) else { return nil }
        return .link(target)
    }
    /// What the link at a character points to.
    private func target(_ at: Int) -> String? {
        var range = NSRange()
        guard view.textStorage.attribute(.target, at: at, longestEffectiveRange: &range, in: NSRange(location: 0, length: view.textStorage.length)) != nil else { return nil }
        let all = view.textStorage.string, text = (all as NSString).substring(with: range)
        if let found = text.firstMatch(of: /\]\(\s*<?([^)>\s]+)/) { return String(found.1) }
        if let found = text.firstMatch(of: /\[\[([^\]|]+)/) { return String(found.1) }
        if let found = text.firstMatch(of: /<?((?:https?:\/\/|mailto:|www\.)[^>\s]+)/) { return found.1.hasPrefix("www.") ? "https://\(found.1)" : String(found.1) }
        if let found = text.firstMatch(of: /\[\^([^\]]+)\]/) { return "#fn-\(found.1)" }
        // `[words][name]` or `[name]`, given its address elsewhere.
        if let found = text.firstMatch(of: /\[([^\[\]]+)\]\s*$/) {
            let name = NSRegularExpression.escapedPattern(for: String(found.1))
            if let line = all.range(of: "(?mi)^ {0,3}\\[\(name)\\]:\\s*<?[^>\\s]+", options: .regularExpression) { return all[line].split(separator: ":", maxSplits: 1).last.map { $0.trimmingCharacters(in: CharacterSet(charactersIn: " <>")) } }
        }
        return nil
    }

    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if gesture === twice { return block(at: touch.location(in: view)) != nil }
        return !views.values.contains { touch.view?.isDescendant(of: $0) ?? false }
    }
    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        if gesture === tap { return hit(gesture.location(in: view)) != nil }
        return true
    }
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        gesture === tap && other.view === view && other is UITapGestureRecognizer && other !== twice
    }
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { gesture === twice }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        switch hit(gesture.location(in: view)) {
        case .fold(let key, let open): fold(key, open ? 1 : 0)
        case .task(let at): tick(at)
        case .link(let target): actions?.link(target)
        case .lines(let line): foldLines(line)
        case .hint(let at):
            view.selectedRange = NSRange(location: NSMaxRange(view.manager.hints[at].range), length: 0)
            menu.presentEditMenu(with: UIEditMenuConfiguration(identifier: at as NSNumber, sourcePoint: gesture.location(in: view)))
        case nil: break
        }
    }
    func editMenuInteraction(_ interaction: UIEditMenuInteraction, menuFor configuration: UIEditMenuConfiguration, suggestedActions: [UIMenuElement]) -> UIMenu? {
        guard let at = configuration.identifier as? Int, view.manager.hints.indices.contains(at) else { return nil }
        let hint = view.manager.hints[at]
        return UIMenu(children: [UIAction(title: hint.fix) { [weak self] _ in self?.writer.replace(hint.range, hint.fix) }])
    }
    private func foldLines(_ line: Int) {
        guard let last, last.starts.indices.contains(line), let end = last.regions[line] else { return }
        let start = last.starts[line]
        if let at = folded.firstIndex(of: start) { folded.remove(at: at) } else {
            folded.append(start)
            // A caret among the lines goes to the end of the one that stays.
            let from = last.starts[line + 1], to = end + 1 < last.starts.count ? last.starts[end + 1] : view.textStorage.length
            if view.selectedRange.location >= from, view.selectedRange.location <= to { view.selectedRange = NSRange(location: from - 1, length: 0) }
        }
        UISelectionFeedbackGenerator().selectionChanged()
        run()
    }

    // MARK: Drops

    func textDroppableView(_ view: UIView & UITextDroppable, proposalForDrop drop: UITextDropRequest) -> UITextDropProposal {
        guard drop.dropSession.localDragSession == nil, drop.dropSession.hasItemsConforming(toTypeIdentifiers: [UTType.image, .markdown, .rezeNote].map(\.identifier)) else { return drop.suggestedProposal }
        let taken = UITextDropProposal(operation: .copy)
        taken.dropPerformer = .delegate
        return taken
    }
    func textDroppableView(_ view: UIView & UITextDroppable, willPerformDrop drop: UITextDropRequest) {
        guard drop.dropSession.localDragSession == nil, drop.dropSession.hasItemsConforming(toTypeIdentifiers: [UTType.image, .markdown, .rezeNote].map(\.identifier)) else { return }
        self.view.selectedRange = NSRange(location: self.view.offset(from: self.view.beginningOfDocument, to: drop.dropPosition), length: 0)
        Drops.take(drop.dropSession.items.map(\.itemProvider), Router.shared)
    }

    /// A double tap on one of Read's cards edits its Markdown; a table copies as a picture, as everywhere.
    @objc private func tappedTwice(_ gesture: UITapGestureRecognizer) {
        guard let block = block(at: gesture.location(in: view)), !block.nodes.contains(where: { $0 is TableNode }) else { return }
        edit(block)
    }
    private func edit(_ block: LiveBlock) {
        view.becomeFirstResponder()
        view.selectedRange = NSRange(location: NSMaxRange(block.range), length: 0)
    }

    // MARK: Typing

    func textStorage(_ storage: NSTextStorage, didProcessEditing mask: NSTextStorage.EditActions, range: NSRange, changeInLength delta: Int) {
        guard mask.contains(.editedCharacters), !applying else { return }
        edits += 1
        let before = NSMaxRange(range) - delta
        func moved(_ at: Int) -> Int? { at <= range.location ? at : at >= before ? at + delta : nil }
        if !folded.isEmpty { folded = folded.compactMap(moved) }
        if !view.manager.hints.isEmpty {
            view.manager.hints = view.manager.hints.compactMap { hint in
                if NSMaxRange(hint.range) < range.location { return hint }
                return hint.range.location > before ? (NSRange(location: hint.range.location + delta, length: hint.range.length), hint.fix) : nil
            }
        }
        if var old = stale {
            // What was changed before moves with what changes now.
            if range.location <= old.location { old.location = max(old.location + delta, range.location) } else if range.location < NSMaxRange(old) { old.length = max(old.length + delta, 0) }
            stale = NSUnionRange(old, range)
        } else { stale = range.length > 0 ? range : NSRange(location: range.location, length: min(1, max(storage.length - range.location, 0))) }
    }
    func textViewDidChange(_ view: UITextView) {
        note.edited(view.text)
        NotificationCenter.default.post(name: .edited, object: note)
        if grammarOn { proofread(after: 0.7) }
        writer.suggest()
        writer.look()
        run(after: view.textStorage.length > 100_000 ? 0.15 : 0.02)
    }
    func textViewDidChangeSelection(_ view: UITextView) {
        tidyTyping()
        guard view.isFirstResponder else { return }
        if writer.menu != nil { writer.suggest() }
        writer.look()
        if !source { run() }
        if AppSettings.shared.typewriterScroll { follow() }
    }
    func textViewDidBeginEditing(_ view: UITextView) { writer.writing = true; writer.look(); run() }
    func textViewDidEndEditing(_ view: UITextView) { writer.writing = false; writer.menu = nil; writer.suggest(); run() }
    func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool { !writer.typed(text, in: range) }

    /// Keeps the caret in sight, or in the middle for typewriter scrolling.
    private func follow() {
        guard view.isFirstResponder, !view.isDragging, let end = view.selectedTextRange?.end else { return }
        let caret = view.caretRect(for: end)
        guard caret.minY.isFinite, caret.height < 1000 else { return }
        let top = view.contentOffset.y + view.contentInset.top, bottom = view.contentOffset.y + view.bounds.height - view.contentInset.bottom
        var y = view.contentOffset.y
        if AppSettings.shared.typewriterScroll { y = caret.midY - view.contentInset.top - (bottom - top) * 0.45 }
        else if caret.maxY + 12 > bottom { y += caret.maxY + 12 - bottom } else if caret.minY - 8 < top { y -= top - caret.minY + 8 }
        y = min(max(y, -view.contentInset.top), max(view.contentSize.height + view.contentInset.bottom - view.bounds.height, -view.contentInset.top))
        if abs(y - view.contentOffset.y) > 1 { view.setContentOffset(CGPoint(x: 0, y: y), animated: AppSettings.shared.typewriterScroll && AppSettings.shared.motion) }
    }

    /// Paste as every Reze does: a picture is kept with the note, an address over words links them,
    /// a YouTube address becomes a card, rich text becomes Markdown, LaTeX is put right. True when handled.
    func pasted() -> Bool {
        let board = UIPasteboard.general, all = view.text as NSString, chosen = view.selectedRange
        guard let words = board.string else { return board.image.map(insert) ?? false }
        let from = max(chosen.location - 16_384, 0), before = all.substring(with: NSRange(location: from, length: chosen.location - from))
        let code = Core.edit("inCode", ["before": before]) as? Bool ?? false
        let plain = words.trimmingCharacters(in: .whitespacesAndNewlines)
        // An SVG copied as text goes in as a picture, except in code.
        if !code, plain.hasSuffix("</svg>"), plain.hasPrefix("<svg") || (plain.hasPrefix("<?xml") && plain.contains("<svg")), let target = note.add(picture: Data(plain.utf8), named: "picture", ending: "svg") {
            writer.replace(chosen, "![](\(target))")
            return true
        }
        var made = Core.edit("paste", ["clip": words, "selection": all.substring(with: chosen), "before": before, "cards": AppSettings.shared.youtubeCards]) as? String
        if made == nil, !code, let data = board.data(forPasteboardType: "public.html"), let html = String(data: data, encoding: .utf8),
           let markdown = Core.edit("html", ["html": html]) as? String, !markdown.isEmpty, markdown != plain { made = markdown }
        if made == nil, AppSettings.shared.latexAutofix { made = Core.edit("repairPaste", ["text": words, "before": before]) as? String }
        writer.replace(chosen, made ?? words)
        return true
    }
    @discardableResult func insert(_ picture: UIImage) -> Bool {
        guard let data = picture.pngData(), let target = note.add(picture: data, named: "image", ending: "png") else { return false }
        writer.replace(view.selectedRange, "![](\(target))")
        return true
    }
    /// The whole note changed by a tool, as one step for undo.
    func rewrite(_ next: String) {
        let old = view.text as NSString, new = next as NSString
        var head = 0, tail = 0
        let least = min(old.length, new.length)
        while head < least, old.character(at: head) == new.character(at: head) { head += 1 }
        while tail < least - head, old.character(at: old.length - 1 - tail) == new.character(at: new.length - 1 - tail) { tail += 1 }
        writer.replace(NSRange(location: head, length: old.length - tail - head), new.substring(with: NSRange(location: head, length: new.length - tail - head)))
    }

    // MARK: Places

    func topPlace() -> Int {
        guard view.contentOffset.y > -view.contentInset.top + 1, view.textStorage.length > 0, let container = view.manager.textContainers.first else { return 0 }
        let y = view.contentOffset.y + view.contentInset.top - view.textContainerInset.top + 2
        return view.manager.characterIndexForGlyph(at: view.manager.glyphIndex(for: CGPoint(x: 0, y: max(y, 0)), in: container))
    }
    func go(to place: Int, animated: Bool, share: CGFloat = 0) {
        // Lines folded away open for a place among them.
        if source, let last, let line = last.folded.first(where: { place >= last.starts[$0 + 1] && place < ((last.regions[$0] ?? 0) + 1 < last.starts.count ? last.starts[last.regions[$0]! + 1] : view.textStorage.length + 1) }) {
            folded.removeAll { $0 == last.starts[line] }
            returnTo = place
            return run()
        }
        view.layoutIfNeeded()
        guard let y = lineTop(place) else { return }
        view.manager.ensureLayout(for: view.textContainer)
        view.layoutIfNeeded()
        let last = max(view.contentSize.height + view.contentInset.bottom - view.bounds.height, -view.contentInset.top)
        view.setContentOffset(CGPoint(x: 0, y: place <= 0 && share == 0 ? -view.contentInset.top : min(max(y - view.contentInset.top - 8 - share * (view.bounds.height - view.contentInset.top - view.contentInset.bottom), -view.contentInset.top), last)), animated: animated && !UIAccessibility.isReduceMotionEnabled)
    }
    func scrollViewDidScroll(_ scroll: UIScrollView) {
        let moved = scroll.contentOffset.y - lastOffset
        lastOffset = scroll.contentOffset.y
        #if DEBUG
        if FrameMeter.on { note.place = topPlace(); actions?.placed(note.place); actions?.scrolled(moved, false) }
        #endif
        guard scroll.isDragging || scroll.isDecelerating else { return }
        note.place = topPlace()
        actions?.placed(note.place)
        if !view.isFirstResponder { actions?.scrolled(moved, scroll.contentOffset.y <= -view.contentInset.top + 4) }
    }

    @objc private func pictureCame() { run(after: 0.15) }
    @objc private func keyboard(_ notification: Notification) {
        guard let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect, let window = view.window else { return }
        let covered = max(view.convert(view.bounds, to: window).maxY - window.convert(frame, from: nil).minY, 0)
        let bar: CGFloat = covered > 0 && AppSettings.shared.formatButtons ? 64 : 0
        view.keyboard = covered > 0 ? covered + bar : 0
        DispatchQueue.main.async { self.follow() }
    }
}
