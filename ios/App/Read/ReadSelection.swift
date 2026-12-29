import UIKit

/// Selecting words on the read page the way iOS does: its own handles, loupe
/// and menu, over the page's texts read as one.
final class ReadSelection: UIView, UITextInput, UIGestureRecognizerDelegate {
    private unowned let page: ReadPage
    private struct Piece { let node: TextNode; let origin: CGPoint; let start: Int; var end: Int { start + node.block.text.length } }
    private var pieces: [Piece] = []
    private var text = NSMutableString()
    private var stale = true
    private let interaction = UITextInteraction(for: .nonEditable)
    private weak var twice: UITapGestureRecognizer?
    private var chosen = NSRange(location: 0, length: 0)

    final class Place: UITextPosition { let at: Int; init(_ at: Int) { self.at = at } }
    final class Stretch: UITextRange {
        let range: NSRange
        init(_ range: NSRange) { self.range = range }
        override var start: UITextPosition { Place(range.location) }
        override var end: UITextPosition { Place(NSMaxRange(range)) }
        override var isEmpty: Bool { range.length == 0 }
    }
    final class Box: UITextSelectionRect {
        let box: CGRect, first: Bool, last: Bool
        init(_ box: CGRect, _ first: Bool, _ last: Bool) { (self.box, self.first, self.last) = (box, first, last) }
        override var rect: CGRect { box }
        override var containsStart: Bool { first }
        override var containsEnd: Bool { last }
        override var writingDirection: NSWritingDirection { .leftToRight }
        override var isVertical: Bool { false }
    }

    init(_ page: ReadPage) {
        self.page = page
        super.init(frame: .zero)
        backgroundColor = .clear
        interaction.textInput = self
        addInteraction(interaction)
        // A double tap on a table copies it as a picture; elsewhere it takes a word.
        let twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
        twice.numberOfTapsRequired = 2
        twice.delegate = self
        addGestureRecognizer(twice)
        for own in interaction.gesturesForFailureRequirements { own.require(toFail: twice) }
        self.twice = twice
    }
    required init?(coder: NSCoder) { fatalError() }

    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool { gesture !== twice || page.table(at: convert(touch.location(in: self), to: page.content)) != nil }
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool { gesture === twice && other.view === self && other is UITapGestureRecognizer }
    @objc private func tappedTwice(_ gesture: UITapGestureRecognizer) {
        _ = clear()
        page.table(at: convert(gesture.location(in: self), to: page.content))?.doubleTapped?()
    }

    /// The page was laid out again.
    func renew() { stale = true; _ = clear() }
    var selectedWords: String { selectedTextRange.flatMap { text(in: $0) } ?? "" }
    /// Lets the selection go. True when there was one.
    func clear() -> Bool {
        guard chosen.length > 0 else { return false }
        inputDelegate?.selectionWillChange(self)
        chosen = NSRange(location: 0, length: 0)
        inputDelegate?.selectionDidChange(self)
        resignFirstResponder()
        return true
    }
    private func gather() {
        guard stale else { return }
        stale = false
        pieces = []
        text = NSMutableString()
        for place in page.placed {
            for node in place.row.nodes {
                for (part, origin) in node.texts(CGPoint(x: 0, y: place.top)) where part.block.text.length > 0 {
                    if text.length > 0 { text.append("\n") }
                    pieces.append(Piece(node: part, origin: origin, start: text.length))
                    text.append(part.block.text.string)
                }
            }
        }
    }
    private func piece(_ at: Int) -> Piece? {
        gather()
        return pieces.last { $0.start <= at } ?? pieces.first
    }
    private func words(_ range: NSRange) -> String {
        gather()
        return pieces.compactMap { piece -> String? in
            let part = NSIntersectionRange(range, NSRange(location: piece.start, length: piece.end - piece.start))
            return part.length > 0 ? piece.node.block.copied(NSRange(location: part.location - piece.start, length: part.length)) : nil
        }.joined(separator: "\n")
    }

    // Touches pass to pictures, buttons and boxes under it; words are its own.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        guard bounds.contains(point) else { return false }
        if chosen.length > 0 { return true }
        let place = convert(point, to: page.content)
        return page.words(at: place) != nil && page.link(at: place) == nil && !page.takes(convert(point, to: page.content))
    }
    override var canBecomeFirstResponder: Bool { true }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        switch action {
        case #selector(copy(_:)): chosen.length > 0
        case #selector(selectAll(_:)): true
        default: super.canPerformAction(action, withSender: sender)
        }
    }
    override func copy(_ sender: Any?) { UIPasteboard.general.string = words(chosen); _ = clear() }
    override func selectAll(_ sender: Any?) { gather(); inputDelegate?.selectionWillChange(self); chosen = NSRange(location: 0, length: text.length); inputDelegate?.selectionDidChange(self) }

    // MARK: UITextInput

    var inputDelegate: UITextInputDelegate?
    lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)
    var hasText: Bool { gather(); return text.length > 0 }
    func insertText(_ text: String) {}
    func deleteBackward() {}
    func text(in range: UITextRange) -> String? { gather(); let r = (range as! Stretch).range; return NSMaxRange(r) <= text.length ? words(r) : nil }
    func replace(_ range: UITextRange, withText text: String) {}
    var selectedTextRange: UITextRange? {
        get { Stretch(chosen) }
        set { gather(); if let r = (newValue as? Stretch)?.range { chosen = NSIntersectionRange(r, NSRange(location: 0, length: text.length)) } else { chosen = NSRange(location: 0, length: 0) } }
    }
    var markedTextRange: UITextRange? { nil }
    var markedTextStyle: [NSAttributedString.Key: Any]?
    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {}
    func unmarkText() {}
    var beginningOfDocument: UITextPosition { Place(0) }
    var endOfDocument: UITextPosition { gather(); return Place(text.length) }
    func textRange(from: UITextPosition, to: UITextPosition) -> UITextRange? {
        let a = (from as! Place).at, b = (to as! Place).at
        return Stretch(NSRange(location: min(a, b), length: abs(b - a)))
    }
    func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        gather()
        let at = (position as! Place).at + offset
        return at >= 0 && at <= text.length ? Place(at) : nil
    }
    func position(from position: UITextPosition, in direction: UITextLayoutDirection, offset: Int) -> UITextPosition? {
        self.position(from: position, offset: direction == .left || direction == .up ? -offset : offset)
    }
    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let a = (position as! Place).at, b = (other as! Place).at
        return a < b ? .orderedAscending : a > b ? .orderedDescending : .orderedSame
    }
    func offset(from: UITextPosition, to: UITextPosition) -> Int { (to as! Place).at - (from as! Place).at }
    func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection) -> UITextPosition? { direction == .left || direction == .up ? range.start : range.end }
    func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection) -> UITextRange? {
        let at = (position as! Place).at
        return direction == .left || direction == .up ? Stretch(NSRange(location: 0, length: at)) : textRange(from: position, to: endOfDocument)
    }
    func baseWritingDirection(for position: UITextPosition, in direction: UITextStorageDirection) -> NSWritingDirection { .natural }
    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}
    func firstRect(for range: UITextRange) -> CGRect { selectionRects(for: range).first?.rect ?? .zero }
    func caretRect(for position: UITextPosition) -> CGRect {
        let at = (position as! Place).at
        guard let piece = piece(at) else { return .zero }
        return piece.node.block.caret(min(at - piece.start, piece.node.block.text.length)).offsetBy(dx: piece.origin.x, dy: piece.origin.y)
    }
    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        gather()
        let r = (range as! Stretch).range
        var out: [CGRect] = []
        for piece in pieces where piece.start < NSMaxRange(r) && piece.end > r.location {
            let part = NSIntersectionRange(r, NSRange(location: piece.start, length: piece.end - piece.start))
            out += piece.node.block.rects(NSRange(location: part.location - piece.start, length: part.length)).map { $0.offsetBy(dx: piece.origin.x, dy: piece.origin.y) }
        }
        return out.enumerated().map { Box($1, $0 == 0, $0 == out.count - 1) }
    }
    func closestPosition(to point: CGPoint) -> UITextPosition? {
        gather()
        func away(_ piece: Piece) -> CGFloat {
            let box = CGRect(origin: piece.origin, size: piece.node.frame.size)
            let dy = max(box.minY - point.y, 0, point.y - box.maxY), dx = max(box.minX - point.x, 0, point.x - box.maxX)
            return dy * 4 + dx
        }
        guard let near = pieces.min(by: { away($0) < away($1) }) else { return Place(0) }
        return Place(near.start + near.node.block.index(at: CGPoint(x: point.x - near.origin.x, y: point.y - near.origin.y)))
    }
    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        guard let at = (closestPosition(to: point) as? Place)?.at else { return nil }
        let r = (range as! Stretch).range
        return Place(min(max(at, r.location), NSMaxRange(r)))
    }
    func characterRange(at point: CGPoint) -> UITextRange? {
        guard let at = (closestPosition(to: point) as? Place)?.at, at < text.length else { return nil }
        return Stretch(text.rangeOfComposedCharacterSequence(at: at))
    }
}

extension ReadPage {
    func table(at point: CGPoint) -> TableView? {
        var found: TableView?
        func visit(_ view: UIView) {
            guard found == nil, view !== selection, !view.isHidden, view.bounds.contains(view.convert(point, from: content)) else { return }
            if let table = view as? TableView { found = table } else { view.subviews.forEach(visit) }
        }
        visit(content)
        return found
    }
    /// Whether something of its own answers a tap there: a link, a button, a box.
    func takes(_ point: CGPoint) -> Bool {
        var takes = false
        func visit(_ view: UIView) {
            guard !takes, view !== selection, !view.isHidden, view.point(inside: view.convert(point, from: content), with: nil) else { return }
            if view is UIControl || view is TaskView || (view as? BoxView)?.tap != nil { takes = true }
            view.subviews.forEach(visit)
        }
        visit(content)
        return takes
    }
}
