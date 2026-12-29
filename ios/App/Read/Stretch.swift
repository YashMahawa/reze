import SwiftUI
import UIKit

/// The give at a scroller's ends. Its content stretches from the end that was
/// reached and springs back, in place of sliding off and leaving bare ground.
final class Stretch {
    private var watch: NSKeyValueObservation?

    /// `titled`: whether a large title, or the turning wheel, comes down with the pull. The content then goes with it as it stretches.
    init(_ scroll: UIScrollView, sideways: Bool = false, titled: @escaping (UIScrollView) -> Bool = { _ in false }) {
        watch = scroll.observe(\.contentOffset, options: [.new]) { [unowned self] scroll, _ in self.follow(scroll, sideways, titled) }
    }

    private func follow(_ scroll: UIScrollView, _ sideways: Bool, _ titled: (UIScrollView) -> Bool) {
        let inset = scroll.adjustedContentInset, size = scroll.bounds.size, content = scroll.contentSize
        let room = sideways ? size.width : size.height, offset = sideways ? scroll.contentOffset.x : scroll.contentOffset.y
        let near = sideways ? inset.left : inset.top, far = sideways ? inset.right : inset.bottom
        let start = -near, end = max((sideways ? content.width : content.height) + far - room, start)
        let past = offset < start ? offset - start : max(offset - end, 0)
        // While fingers zoom, the page may stand past its ends.
        guard abs(past) > 0.25, room > 0, !scroll.isZooming, !scroll.isZoomBouncing, !UIAccessibility.isReduceMotionEnabled else {
            if !CATransform3DIsIdentity(scroll.layer.sublayerTransform) { set(scroll, CATransform3DIdentity) }
            return
        }
        // Quick to give, then ever stiffer.
        let k = 1 + 0.16 * (1 - exp(-3 * abs(past) / room))
        // The end stands still on the screen: `edge` is where it rests, `now` where the scroller has it.
        let rest = past < 0 ? near : room - far, now = rest - past, edge = past < 0 && titled(scroll) ? now : rest
        // Around the middle of the box, as the layer's own point is.
        let shift = edge - k * now + (k - 1) * room / 2
        set(scroll, sideways ? CATransform3DTranslate(CATransform3DIdentity, shift, 0, 0).scaled(k, 1) : CATransform3DTranslate(CATransform3DIdentity, 0, shift, 0).scaled(1, k))
    }
    private func set(_ scroll: UIScrollView, _ transform: CATransform3D) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        scroll.layer.sublayerTransform = transform
        // A fade over the ends takes the same transform, though it should stand still.
        scroll.layer.mask?.transform = CATransform3DInvert(transform)
        CATransaction.commit()
    }
}

private extension CATransform3D {
    /// Scales first, then does what it did.
    func scaled(_ x: CGFloat, _ y: CGFloat) -> CATransform3D { CATransform3DConcat(CATransform3DMakeScale(x, y, 1), self) }
}

extension View {
    /// Gives a list or a scrolling page the same stretch as a note.
    func stretchy() -> some View { background(StretchFinder().accessibilityHidden(true)) }
}

/// SwiftUI doesn't hand out its scroller: this stands behind it and looks for the nearest one.
private struct StretchFinder: UIViewRepresentable {
    func makeUIView(context: Context) -> Seeker { Seeker() }
    func updateUIView(_ view: Seeker, context: Context) { view.setNeedsLayout() }

    final class Seeker: UIView {
        private weak var found: UIScrollView?
        private var stretch: Stretch?
        override init(frame: CGRect) { super.init(frame: frame); isUserInteractionEnabled = false }
        required init?(coder: NSCoder) { fatalError() }
        override func didMoveToWindow() { super.didMoveToWindow(); if window != nil { DispatchQueue.main.async { [weak self] in self?.seek() } } }
        override func layoutSubviews() { super.layoutSubviews(); seek() }

        /// The bar over the page; taller than its buttons while it shows a large title.
        private var bar: UINavigationBar? {
            var next: UIResponder? = self
            while let here = next {
                if let bar = (here as? UIViewController)?.navigationController?.navigationBar { return bar.isHidden ? nil : bar }
                next = here.next
            }
            return nil
        }
        private func seek() {
            guard window != nil, bounds.width > 0, found?.window == nil else { return }
            let middle = convert(CGPoint(x: bounds.midX, y: bounds.midY), to: nil)
            var above = superview
            while let here = above {
                if let scroll = first(in: here, middle) {
                    found = scroll
                    stretch = Stretch(scroll) { [weak self] in $0.refreshControl != nil || self?.bar?.bounds.height ?? 0 > 72 }
                    return
                }
                above = here.superview
            }
        }
        private func first(in view: UIView, _ middle: CGPoint) -> UIScrollView? {
            var row = view.subviews
            while !row.isEmpty {
                for case let scroll as UIScrollView in row where scroll.bounds.contains(scroll.convert(middle, from: nil)) { return scroll }
                row = row.flatMap(\.subviews)
            }
            return nil
        }
    }
}
