import UIKit

extension UIView {
    /// The controller on top, to present from.
    var front: UIViewController? {
        var top = window?.rootViewController
        while let next = top?.presentedViewController, !next.isBeingDismissed { top = next }
        return top
    }
}

/// A round glass button for the full-screen views.
private func glassButton(_ symbol: String, _ name: String, _ act: @escaping (UIButton) -> Void) -> UIButton {
    var look = UIButton.Configuration.glass()
    look.image = UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .medium))
    look.cornerStyle = .capsule
    let button = UIButton(configuration: look, primaryAction: UIAction { act($0.sender as! UIButton) })
    button.accessibilityLabel = name
    button.widthAnchor.constraint(equalToConstant: 48).isActive = true
    button.heightAnchor.constraint(equalToConstant: 48).isActive = true
    return button
}

/// A picture, drawing or equation over the whole screen: pinch or double-tap
/// to look closer, pull down to close.
final class Viewer: UIViewController, UIScrollViewDelegate, UIGestureRecognizerDelegate {
    private let draw: (CGFloat, CGSize) -> CGImage?
    private let name: String, copied: String?, code: String?, ground: Colour, sharpens: Bool
    private let scroll = UIScrollView(), picture = UIImageView()
    private var natural = CGSize.zero, sharp: CGFloat = 1, tools = UIStackView(), drawn = false

    /// The picture's own file when it is a GIF: it plays, and is shared as it is.
    var file: Asset?
    private var moving: Moving?
    /// `draw` gives the picture at a zoom, fitted to a screen.
    init(name: String, copied: String?, code: String? = nil, ground: Colour, sharpens: Bool, draw: @escaping (CGFloat, CGSize) -> CGImage?) {
        self.code = code
        (self.name, self.copied, self.ground, self.sharpens, self.draw) = (name, copied, ground, sharpens, draw)
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .overFullScreen
        modalTransitionStyle = .crossDissolve
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        view.backgroundColor = ground.ui
        overrideUserInterfaceStyle = ground.luminance < 0.4 ? .dark : .light
        scroll.delegate = self
        scroll.maximumZoomScale = 8
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.showsVerticalScrollIndicator = false
        scroll.showsHorizontalScrollIndicator = false
        picture.contentMode = .scaleToFill
        picture.isAccessibilityElement = true
        picture.accessibilityLabel = name
        picture.accessibilityTraits = .image
        view.addSubview(scroll)
        scroll.addSubview(picture)
        let double = UITapGestureRecognizer(target: self, action: #selector(closer)), single = UITapGestureRecognizer(target: self, action: #selector(toggleTools))
        double.numberOfTapsRequired = 2
        single.require(toFail: double)
        let pull = UIPanGestureRecognizer(target: self, action: #selector(pulled))
        pull.delegate = self
        [double, single, pull].forEach(scroll.addGestureRecognizer)
        tools = UIStackView(arrangedSubviews: [
            glassButton("square.on.square", String(localized: "Copy")) { [weak self] _ in self?.copyOut() },
            glassButton("square.and.arrow.up", String(localized: "Share")) { [weak self] from in self?.share(from) },
            glassButton("xmark", String(localized: "Close")) { [weak self] _ in self?.dismiss(animated: true) },
        ])
        if let code {
            tools.insertArrangedSubview(glassButton("chevron.left.forwardslash.chevron.right", String(localized: "Copy source")) { button in
                UIPasteboard.general.string = code
                button.configuration?.image = UIImage(systemName: "checkmark")
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { button.configuration?.image = UIImage(systemName: "chevron.left.forwardslash.chevron.right", withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .medium)) }
            }, at: 0)
        }
        tools.spacing = 10
        tools.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(tools)
        NSLayoutConstraint.activate([tools.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
                                     tools.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -16)])
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard scroll.frame != view.bounds else { return }
        scroll.zoomScale = 1
        scroll.frame = view.bounds
        redraw(1)
    }

    private func redraw(_ zoom: CGFloat) {
        let room = view.bounds.size, draw = draw
        sharp = zoom
        ReadPage.drawing.async {
            let made = draw(zoom, room)
            DispatchQueue.main.async { [weak self] in
                guard let self, let made, self.view.bounds.size == room else { return }
                self.picture.image = UIImage(cgImage: made)
                guard zoom == 1 else { return }
                let size = CGSize(width: made.width, height: made.height)
                let k = min((room.width - 24) / size.width, (room.height - self.view.safeAreaInsets.top - self.view.safeAreaInsets.bottom - 70) / size.height)
                self.natural = CGSize(width: size.width * k, height: size.height * k)
                self.picture.bounds.size = self.natural
                self.scroll.contentSize = self.natural
                self.centre()
                self.move()
            }
        }
    }
    private func move() {
        guard moving == nil, Moving.allowed, let file else { return }
        let side = max(natural.width, natural.height) * traitCollection.displayScale
        ReadPage.drawing.async { [weak self] in
            guard let data = file.data(), let found = Moving(data, pixels: side) else { return }
            DispatchQueue.main.async { if let self { self.moving = found; found.play(in: self.picture) } }
        }
    }
    override func viewWillDisappear(_ animated: Bool) { super.viewWillDisappear(animated); if isBeingDismissed { moving?.stop() } }
    private func centre() {
        let content = scroll.contentSize, room = scroll.bounds.size
        picture.center = CGPoint(x: max(content.width, room.width) / 2, y: max(content.height, room.height) / 2)
    }
    func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }
    func scrollViewDidZoom(_ scrollView: UIScrollView) { centre() }
    func scrollViewDidEndZooming(_ scrollView: UIScrollView, with view: UIView?, atScale scale: CGFloat) {
        let wanted: CGFloat = scale > 4 ? 6 : scale > 2 ? 4 : scale > 1.2 ? 2 : 1
        if sharpens, wanted > sharp { redraw(wanted) }
    }

    @objc private func closer(_ tap: UITapGestureRecognizer) {
        guard scroll.zoomScale < 1.1 else { return scroll.setZoomScale(1, animated: true) }
        let at = tap.location(in: picture), size = CGSize(width: scroll.bounds.width / 2.5, height: scroll.bounds.height / 2.5)
        scroll.zoom(to: CGRect(x: at.x - size.width / 2, y: at.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }
    @objc private func toggleTools() { UIView.animate(withDuration: 0.2) { self.tools.alpha = self.tools.alpha > 0 ? 0 : 1 } }
    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard let pan = gesture as? UIPanGestureRecognizer else { return true }
        let speed = pan.velocity(in: view)
        return scroll.zoomScale < 1.05 && speed.y > abs(speed.x)
    }
    @objc private func pulled(_ pan: UIPanGestureRecognizer) {
        let down = max(pan.translation(in: view).y, 0), share = min(down / view.bounds.height, 1)
        switch pan.state {
        case .changed:
            scroll.transform = CGAffineTransform(translationX: pan.translation(in: view).x * 0.5, y: down).scaledBy(x: 1 - share * 0.4, y: 1 - share * 0.4)
            view.backgroundColor = ground.alpha(1 - share * 1.4).ui
            tools.alpha = 1 - share * 4
        case .ended where down > 120 || pan.velocity(in: view).y > 900: dismiss(animated: true)
        case .ended, .cancelled:
            UIView.animate(withDuration: 0.35, delay: 0, usingSpringWithDamping: 0.85, initialSpringVelocity: 0) {
                self.scroll.transform = .identity; self.view.backgroundColor = self.ground.ui; self.tools.alpha = 1
            }
        default: break
        }
    }

    private func copyOut() {
        if let copied { UIPasteboard.general.string = copied } else if let image = picture.image { UIPasteboard.general.image = image }
        UINotificationFeedbackGenerator().notificationOccurred(.success)
    }
    private func share(_ from: UIView) {
        // A moving picture goes as it is, not as one of its frames.
        let whole = moving == nil ? nil : file?.data()
        guard let data = whole ?? picture.image?.pngData() else { return }
        let ending = whole.map { $0.starts(with: [0x47]) ? "gif" : $0.starts(with: [0x52]) ? "webp" : "png" } ?? "png"
        let clean = name.replacingOccurrences(of: "/", with: "-").prefix(60)
        let file = FileManager.default.temporaryDirectory.appending(path: "\(clean.isEmpty ? "Picture" : clean).\(ending)")
        guard (try? data.write(to: file)) != nil else { return }
        let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = from
        present(sheet, animated: true)
    }
}

extension Viewer {
    static func picture(_ source: Pictures.Source, _ style: ReadStyle, _ title: String, from page: ReadPage) {
        var code: String?
        switch source { case .mermaid(let text), .svg(let text): code = text; default: break }
        let viewer = Viewer(name: title, copied: nil, code: code, ground: style.palette.surface, sharpens: source.isDrawing) { zoom, room in
            var own = style
            own.paper = style.palette.surface
            // Enough pixels for the zoom, never more than memory should hold.
            own.display = min(style.display * zoom, 9000 / max(room.width, room.height))
            return Pictures.load(source, own, width: room.width - 24, body: style.size)?.image
        }
        if case .file(let asset) = source, !asset.isSvg { viewer.file = asset }
        page.front?.present(viewer, animated: true)
    }
    static func formula(_ tex: String, _ style: ReadStyle, from page: ReadPage) {
        page.front?.present(Viewer(name: String(localized: "Equation"), copied: tex, ground: style.palette.surface, sharpens: false) { _, _ in
            let formula = Formulas.formula(tex, display: true, scale: Formulas.scale(style.size, style.display) * 3, ink: style.palette.text.hex)
            Formulas.prepare([formula])
            return formula.drawn?.image
        }, animated: true)
    }
}

/// A step deck over the whole screen, one step to a page: beside its picture
/// when the screen is wide, above it when tall.
final class Presenter: UIViewController, UIScrollViewDelegate {
    private let deck: StepDeck, style: ReadStyle, page: ReadPage
    private var stretches: [Stretch] = []
    private let pager = UIScrollView(), count = UILabel(), dots = UIPageControl()
    private var step: Int, pages: [Int: StepPage] = [:], shown: [Int: UIView] = [:], room = CGSize.zero
    private lazy var back = glassButton("chevron.left", String(localized: "Previous step")) { [weak self] _ in self?.turn(-1) }
    private lazy var forward = glassButton("chevron.right", String(localized: "Next step")) { [weak self] _ in self?.turn(1) }

    init(_ deck: StepDeck, _ step: Int, _ style: ReadStyle, _ page: ReadPage) {
        var own = style
        own.size = max(style.size * 1.12, 17)
        own.paper = style.palette.surface
        own.onCard = false
        (self.deck, self.step, self.style, self.page) = (deck, step, own, page)
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
        modalTransitionStyle = .crossDissolve
    }
    required init?(coder: NSCoder) { fatalError() }
    override var prefersStatusBarHidden: Bool { traitCollection.verticalSizeClass == .compact }
    override var keyCommands: [UIKeyCommand]? {
        [UIKeyCommand(input: UIKeyCommand.inputRightArrow, modifierFlags: [], action: #selector(goOn)), UIKeyCommand(input: " ", modifierFlags: [], action: #selector(goOn)),
         UIKeyCommand(input: UIKeyCommand.inputLeftArrow, modifierFlags: [], action: #selector(goBack)), UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(finish))]
    }
    @objc private func goOn() { turn(1) }
    @objc private func goBack() { turn(-1) }
    @objc private func finish() { dismiss(animated: true) }

    override func viewDidLoad() {
        let palette = style.palette
        view.backgroundColor = palette.surface.ui
        overrideUserInterfaceStyle = palette.dark ? .dark : .light
        pager.isPagingEnabled = true
        stretches.append(Stretch(pager, sideways: true))
        pager.showsHorizontalScrollIndicator = false
        pager.contentInsetAdjustmentBehavior = .never
        pager.delegate = self
        view.addSubview(pager)
        count.font = Fonts.ui("Manrope", 14, weight: 700)
        count.textColor = palette.muted.ui
        count.text = "\(step + 1) / \(deck.steps.count)"
        dots.numberOfPages = deck.steps.count
        dots.pageIndicatorTintColor = palette.outlineVariant.ui
        dots.currentPageIndicatorTintColor = palette.primary.ui
        dots.addAction(UIAction { [weak self] _ in if let self { self.turn(self.dots.currentPage - self.step) } }, for: .valueChanged)
        let close = glassButton("xmark", String(localized: "Close")) { [weak self] _ in self?.dismiss(animated: true) }
        for item in [count, close, dots, back, forward] { item.translatesAutoresizingMaskIntoConstraints = false; view.addSubview(item) }
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            close.topAnchor.constraint(equalTo: safe.topAnchor, constant: 6), close.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            count.centerYAnchor.constraint(equalTo: close.centerYAnchor), count.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 24),
            back.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16), back.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -6),
            forward.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16), forward.bottomAnchor.constraint(equalTo: back.bottomAnchor),
            dots.centerXAnchor.constraint(equalTo: view.centerXAnchor), dots.centerYAnchor.constraint(equalTo: back.centerYAnchor),
        ])
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let safe = view.bounds.inset(by: view.safeAreaInsets).inset(by: UIEdgeInsets(top: 60, left: 0, bottom: 60, right: 0))
        guard safe.size != room, safe.width > 0, safe.height > 0 else { return }
        room = safe.size
        pages = [:]
        shown.values.forEach { $0.removeFromSuperview() }
        shown = [:]
        pager.frame = safe
        pager.contentSize = CGSize(width: room.width * CGFloat(deck.steps.count), height: room.height)
        pager.contentOffset.x = room.width * CGFloat(step)
        fill()
    }

    private func fill() {
        count.text = "\(step + 1) / \(deck.steps.count)"
        dots.currentPage = step
        back.isEnabled = step > 0
        forward.isEnabled = step < deck.steps.count - 1
        for index in max(step - 1, 0)...min(step + 1, deck.steps.count - 1) where shown[index] == nil {
            let holder = UIScrollView(frame: CGRect(x: room.width * CGFloat(index), y: 0, width: room.width, height: room.height))
            pager.addSubview(holder)
            stretches.append(Stretch(holder))
            shown[index] = holder
            let deck = deck, inner = CGSize(width: min(room.width - 48, 980), height: room.height - 16), room = room
            var style = style
            style.pictureMaxHeight = inner.height * 0.62
            ReadPage.drawing.async { [weak self] in
                let made = StepPage.beside(deck, index, style, inner) ?? StepPage(deck, index, style, min(inner.width, 680), large: true)
                DispatchQueue.main.async {
                    guard let self, self.room == room, self.shown[index] === holder else { return }
                    let width = made.nodes.map(\.frame.maxX).max() ?? inner.width
                    let wide = StepPage.isWide(inner) ? inner.width : min(inner.width, 680)
                    let sheet = UIView(frame: CGRect(x: (room.width - max(wide, min(width, inner.width))) / 2, y: max((inner.height - made.height) / 2, 8), width: max(wide, width), height: made.height))
                    made.nodes.forEach { sheet.addSubview($0.makeView(self.page)) }
                    holder.contentSize = CGSize(width: room.width, height: made.height + 24)
                    holder.addSubview(sheet)
                }
            }
        }
    }
    private func turn(_ by: Int) {
        let to = min(max(step + by, 0), deck.steps.count - 1)
        guard to != step else { return }
        step = to
        fill()
        pager.setContentOffset(CGPoint(x: room.width * CGFloat(to), y: 0), animated: !UIAccessibility.isReduceMotionEnabled)
        page.remember(deck.key, to)
    }
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard pager.isDragging || pager.isDecelerating, room.width > 0 else { return }
        let at = min(max(Int((pager.contentOffset.x / room.width).rounded()), 0), deck.steps.count - 1)
        if at != step { step = at; fill(); page.remember(deck.key, at) }
    }
}
extension StepPage { static func isWide(_ size: CGSize) -> Bool { size.width > size.height * 1.2 && size.width >= 560 } }
