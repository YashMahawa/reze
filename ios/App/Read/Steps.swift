import UIKit

struct StepDeck {
    let source, title, intro: String
    let steps: [(label: String, body: String)]

    init?(_ source: String) {
        guard let deck = Core.edit("steps", ["text": source]) as? [String: Any], let steps = deck["steps"] as? [[String: Any]], !steps.isEmpty else { return nil }
        self.source = source
        title = deck["title"] as? String ?? ""
        intro = deck["intro"] as? String ?? ""
        self.steps = steps.map { ($0["label"] as? String ?? "", $0["body"] as? String ?? "") }
    }
    /// What the step shown is remembered under.
    var key: String { "steps/\(title)/\(source.hashValue)" }

    private static let parsed = NSCache<NSString, Parsed>()
    private final class Parsed { let items: [ReadItem]; init(_ items: [ReadItem]) { self.items = items } }
    static func items(_ markdown: String) -> [ReadItem] {
        if let known = parsed.object(forKey: markdown as NSString) { return known.items }
        let items = ReadItem.group(foldDetails((try? ReadBlock.parse(markdown)) ?? [], flipped: []))
        parsed.setObject(Parsed(items), forKey: markdown as NSString)
        return items
    }
}

/// One step laid out at a width: its heading, then its text and pictures.
struct StepPage {
    var nodes: [Node]
    var height: CGFloat

    init(_ deck: StepDeck, _ index: Int, _ style: ReadStyle, _ width: CGFloat, large: Bool = false) {
        let step = deck.steps[index], layout = Layout(style: style, width: width), palette = style.palette
        let number = layout.label(String(localized: "Step \(index + 1)").localizedUppercase, large ? 13 : 12, weight: 600, palette.primary, lineHeight: 16)
        var made: [Node] = [number], y: CGFloat = 18
        if !step.label.trimmingCharacters(in: .whitespaces).isEmpty {
            var own = style
            own.ink = palette.text
            let title = Layout(style: own, width: width).paragraph([ReadRun(text: step.label, kind: "text", marks: 0)], size: large ? 26 : 20, weight: 600, leading: 1.27, at: 0, y)
            made.append(title)
            y = title.frame.maxY + 8
        }
        let (body, bottom) = layout.stack(StepDeck.items(step.body), top: y)
        nodes = made + body
        height = bottom
    }

    /// The step's pictures beside its text, for a wide slide.
    static func beside(_ deck: StepDeck, _ index: Int, _ style: ReadStyle, _ size: CGSize) -> StepPage? {
        let items = StepDeck.items(deck.steps[index].body)
        let pictures = items.filter(\.isPicture)
        guard !pictures.isEmpty, size.width > size.height * 1.2, size.width >= 560 else { return nil }
        let left = (size.width - 24) * 1.15 / 2.15, right = size.width - 24 - left
        var own = style
        own.pictureMaxHeight = max((size.height - 12) / CGFloat(pictures.count), 60)
        let (shown, tall) = Layout(style: own, width: left).stack(pictures)
        var text = StepPage(deck, index, style, right, large: true)
        let (body, bottom) = Layout(style: style, width: right).stack(items.filter { !$0.isPicture }, top: text.headingHeight(style, right, deck, index))
        text.nodes = Array(text.nodes.prefix(deck.steps[index].label.trimmingCharacters(in: .whitespaces).isEmpty ? 1 : 2)) + body
        let height = max(size.height, bottom, tall)
        text.nodes = text.nodes.map { $0.moved(left + 24, (height - bottom) / 2) } + shown.map { $0.moved(0, (height - tall) / 2) }
        text.height = height
        return text
    }
    private func headingHeight(_ style: ReadStyle, _ width: CGFloat, _ deck: StepDeck, _ index: Int) -> CGFloat {
        deck.steps[index].label.trimmingCharacters(in: .whitespaces).isEmpty ? 18 : (nodes.count > 1 ? nodes[1].frame.maxY + 8 : 18)
    }
}

/// A `reze-steps` deck as a card in the page: one step at a time, swiped or stepped through.
final class StepsNode: Node {
    let deck: StepDeck, style: ReadStyle
    let head: [Node], headHeight: CGFloat
    let pages: [StepPage], pageHeight: CGFloat
    static let edge: CGFloat = 14, foot: CGFloat = 44

    init(_ deck: StepDeck, _ style: ReadStyle, _ width: CGFloat) {
        self.deck = deck
        var own = style
        own.onCard = true
        own.ink = style.palette.text
        let inner = width - Self.edge * 2
        // The title, with room for the count and the full-screen button beside it.
        let layout = Layout(style: own, width: inner - 108)
        let title = layout.paragraph([ReadRun(text: deck.title, kind: "text", marks: 0)], size: 17, weight: 600, leading: 1.3, at: Self.edge, 0)
        var y = max(title.frame.height, 34)
        var head: [Node] = [title.moved(0, 10 + (y - title.frame.height) / 2)]
        y += 10
        if !deck.intro.isEmpty {
            let (intro, bottom) = Layout(style: own, width: inner).stack(StepDeck.items(deck.intro))
            head += intro.map { $0.moved(Self.edge, y + 4) }
            y += bottom + 4
        }
        self.head = head
        headHeight = y + 8
        var pictured = own
        pictured.pictureMaxHeight = min(style.pictureMaxHeight * 0.65, 400)
        pages = deck.steps.indices.map { StepPage(deck, $0, pictured, inner) }
        // One height for the deck, so the page under it stays still as it turns.
        pageHeight = min(pages.map(\.height).max() ?? 0, 560)
        self.style = own
        super.init(CGRect(x: 0, y: 0, width: width, height: headHeight + pageHeight + 6 + Self.foot + 6))
    }
    override func makeView(_ page: ReadPage) -> UIView { StepsView(self, page) }
}

final class StepsView: UIView, UIScrollViewDelegate {
    let node: StepsNode
    private weak var page: ReadPage?
    private let pager = HeldScroll()
    private let count = UILabel(), dots = UIPageControl()
    private let back = UIButton(type: .system), forward = UIButton(type: .system)
    private var made: [Int: UIView] = [:]
    private lazy var stretches = [Stretch(pager, sideways: true)]
    private(set) var current = 0

    init(_ node: StepsNode, _ page: ReadPage) {
        self.node = node
        self.page = page
        super.init(frame: node.frame)
        let palette = node.style.palette
        backgroundColor = palette.low.ui
        layer.cornerRadius = 16
        layer.cornerCurve = .continuous
        layer.borderWidth = 1
        layer.borderColor = palette.outlineVariant.cg
        clipsToBounds = true
        for part in node.head { addSubview(part.makeView(page)) }

        count.font = Fonts.ui(node.style.font, 13, weight: 600)
        count.textColor = palette.onPrimaryContainer.ui
        count.backgroundColor = palette.primaryContainer.ui
        count.textAlignment = .center
        count.layer.cornerRadius = 13
        count.clipsToBounds = true
        addSubview(count)
        let full = UIButton(type: .system, primaryAction: UIAction { [weak self] _ in
            guard let self else { return }
            self.page?.act(.present(node.deck, self.current, node.style))
        })
        full.setImage(UIImage(systemName: "arrow.up.left.and.arrow.down.right", withConfiguration: UIImage.SymbolConfiguration(pointSize: 14, weight: .semibold)), for: .normal)
        full.tintColor = palette.muted.ui
        full.accessibilityLabel = String(localized: "Present full screen")
        full.frame = CGRect(x: bounds.width - 46, y: 5, width: 44, height: 44)
        addSubview(full)

        pager.frame = CGRect(x: 0, y: node.headHeight, width: bounds.width, height: node.pageHeight)
        pager.contentSize = CGSize(width: bounds.width * CGFloat(node.pages.count), height: node.pageHeight)
        pager.ground = page.content
        pager.isPagingEnabled = true
        _ = stretches
        pager.showsHorizontalScrollIndicator = false
        pager.contentInsetAdjustmentBehavior = .never
        pager.delegate = self
        addSubview(pager)

        let foot = pager.frame.maxY + 6
        for (button, symbol, name, step) in [(back, "chevron.left", String(localized: "Previous step"), -1), (forward, "chevron.right", String(localized: "Next step"), 1)] {
            button.setImage(UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold)), for: .normal)
            button.tintColor = palette.primary.ui
            button.accessibilityLabel = name
            button.addAction(UIAction { [weak self] _ in self.map { $0.turn(to: $0.current + step, animated: true) } }, for: .primaryActionTriggered)
            button.frame = CGRect(x: step < 0 ? 4 : bounds.width - 48, y: foot, width: 44, height: 44)
            addSubview(button)
        }
        dots.numberOfPages = node.pages.count
        dots.currentPageIndicatorTintColor = palette.primary.ui
        dots.pageIndicatorTintColor = palette.outlineVariant.ui
        dots.hidesForSinglePage = true
        dots.isUserInteractionEnabled = false
        dots.frame = CGRect(x: 56, y: foot, width: bounds.width - 112, height: 44)
        addSubview(dots)
        turn(to: page.folds[node.deck.key] ?? 0, animated: false)
    }
    required init?(coder: NSCoder) { fatalError() }

    func turn(to step: Int, animated: Bool) {
        let step = min(max(step, 0), node.pages.count - 1)
        fill(around: step)
        pager.setContentOffset(CGPoint(x: bounds.width * CGFloat(step), y: 0), animated: animated && !UIAccessibility.isReduceMotionEnabled)
        settle(step)
    }

    private func settle(_ step: Int) {
        current = step
        if page?.folds[node.deck.key] ?? 0 != step { page?.remember(node.deck.key, step) }
        dots.currentPage = step
        back.isEnabled = step > 0
        forward.isEnabled = step < node.pages.count - 1
        count.text = "\(step + 1) / \(node.pages.count)"
        let wide = count.intrinsicContentSize.width + 20
        count.frame = CGRect(x: bounds.width - 48 - wide, y: 14, width: wide, height: 26)
    }

    private func fill(around step: Int) {
        guard let page else { return }
        for index in max(step - 1, 0)...min(step + 1, node.pages.count - 1) where made[index] == nil {
            let content = node.pages[index]
            let sheet = UIScrollView(frame: CGRect(x: bounds.width * CGFloat(index), y: 0, width: bounds.width, height: node.pageHeight))
            sheet.contentInsetAdjustmentBehavior = .never
            sheet.contentSize = CGSize(width: bounds.width, height: content.height)
            sheet.alwaysBounceVertical = false
            sheet.isScrollEnabled = content.height > node.pageHeight + 1
            stretches.append(Stretch(sheet))
            let holder = UIView(frame: CGRect(x: StepsNode.edge, y: 0, width: bounds.width - StepsNode.edge * 2, height: content.height))
            for part in content.nodes { holder.addSubview(part.makeView(page)) }
            sheet.addSubview(holder)
            pager.addSubview(sheet)
            made[index] = sheet
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard scrollView.isDragging || scrollView.isDecelerating else { return }
        let step = min(max(Int((pager.contentOffset.x / max(bounds.width, 1)).rounded()), 0), node.pages.count - 1)
        fill(around: step)
        if step != current { settle(step) }
    }
}
