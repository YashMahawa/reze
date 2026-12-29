import SwiftUI
import UIKit

/// Slides the bar at the top away while reading. The bar stays made: hiding it the usual way
/// takes it apart and builds it again, which drops frames in the middle of a scroll, and
/// turns off the swipe that goes back.
struct BarSlide: UIViewRepresentable {
    let away: Bool
    func makeUIView(context: Context) -> Slider { Slider() }
    func updateUIView(_ view: Slider, context: Context) { view.away = away }
    static func dismantleUIView(_ view: Slider, coordinator: ()) { view.leave() }

    final class Slider: UIView {
        var away = false { didSet { if away != oldValue { slide() } } }
        private weak var bar: UINavigationBar?
        override init(frame: CGRect) { super.init(frame: frame); isUserInteractionEnabled = false }
        required init?(coder: NSCoder) { fatalError() }

        private func find() -> UINavigationBar? {
            var next: UIResponder? = self
            while let here = next {
                if let found = (here as? UIViewController)?.navigationController?.navigationBar { return found }
                next = here.next
            }
            return nil
        }
        private func slide() {
            if bar == nil { bar = find() }
            guard let bar else { return }
            let away = away, still = UIAccessibility.isReduceMotionEnabled
            UIView.animate(withDuration: 0.28, delay: 0, options: [.beginFromCurrentState, .curveEaseOut, .allowUserInteraction]) {
                bar.alpha = away ? 0 : 1
                bar.transform = away && !still ? CGAffineTransform(translationX: 0, y: -bar.bounds.height) : .identity
            }
            bar.accessibilityElementsHidden = away
        }
        /// The list behind shows its own bar at once.
        func leave() { if away { away = false }; bar = nil }
        override func willMove(toWindow window: UIWindow?) { super.willMove(toWindow: window); if window == nil { leave() } }
    }
}

/// Whether the bars stand aside. Only the views that move read it, so the note's
/// screen is not gone through again in the middle of a scroll.
@Observable final class Bars { var small = false }

struct BarSlideHost: View {
    let bars: Bars, off: Bool
    var body: some View { BarSlide(away: bars.small && !off) }
}

struct SlidesAway: ViewModifier {
    let bars: Bars, off: Bool
    func body(content: Content) -> some View {
        let away = bars.small && !off
        content.offset(y: away ? 110 : 0).opacity(away ? 0 : 1).allowsHitTesting(!away).accessibilityHidden(away)
            .animation(.snappy(duration: 0.28), value: away)
    }
}

/// The page fades under the bar at the top, or under the clock alone.
struct TopShade: View {
    let bars: Bars, page: Color, tall: CGFloat, clock: CGFloat, fullscreen: Bool, revealed: Bool
    var body: some View {
        let bare = fullscreen ? !revealed : bars.small
        LinearGradient(stops: [.init(color: page.opacity(0.96), location: 0), .init(color: page.opacity(0.82), location: 0.55), .init(color: page.opacity(0), location: 1)], startPoint: .top, endPoint: .bottom)
            .frame(height: bare ? max(fullscreen ? tall : clock, 24) + 22 : tall + 14)
            .animation(.snappy(duration: 0.28), value: bare)
    }
}
