import SwiftUI
import UIKit

/// The ways to see a note, as iOS's own glass control: hold it and the chosen one
/// lifts, follows the finger and settles where it is let go, as the tab bar does.
struct GlassPicker: UIViewRepresentable {
    let names: [String]
    let chosen: Int
    let ink: UIColor, fill: UIColor
    let height: CGFloat
    let choose: (Int) -> Void

    final class Control: UISegmentedControl {
        var choose: (Int) -> Void = { _ in }
        var tall: CGFloat = 48
        override var intrinsicContentSize: CGSize { CGSize(width: super.intrinsicContentSize.width, height: tall) }
        /// Without its own grey ground: the glass it lies on is the ground.
        override func layoutSubviews() {
            super.layoutSubviews()
            for ground in subviews where ground is UIImageView { ground.isHidden = true }
        }
        /// The one in use; while a finger is down the glass may stand on another.
        var chosen = 0
        private(set) var held = false
        @objc func changed() { settle() }

        /// The glass comes to the finger at once, wherever it is put down.
        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            held = true
            if let place = touches.first?.location(in: self), bounds.contains(place), numberOfSegments > 0 {
                let across = Int(place.x / (bounds.width / CGFloat(numberOfSegments)))
                let under = min(max(effectiveUserInterfaceLayoutDirection == .rightToLeft ? numberOfSegments - 1 - across : across, 0), numberOfSegments - 1)
                if under != selectedSegmentIndex { UIView.animate(springDuration: 0.3) { selectedSegmentIndex = under; layoutIfNeeded() } }
            }
            super.touchesBegan(touches, with: event)
        }
        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesEnded(touches, with: event)
            held = false
            settle()
        }
        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesCancelled(touches, with: event)
            held = false
            selectedSegmentIndex = chosen
        }
        private func settle() {
            guard !held, selectedSegmentIndex >= 0, selectedSegmentIndex != chosen else { return }
            chosen = selectedSegmentIndex
            choose(chosen)
        }
    }

    func makeUIView(context: Context) -> Control {
        let control = Control(items: names)
        control.addTarget(control, action: #selector(Control.changed), for: .valueChanged)
        control.backgroundColor = .clear
        control.apportionsSegmentWidthsByContent = false
        control.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        control.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return control
    }
    func updateUIView(_ control: Control, context: Context) {
        control.choose = choose
        control.tall = height
        if names != (0..<control.numberOfSegments).map({ control.titleForSegment(at: $0) ?? "" }) {
            control.removeAllSegments()
            for (index, name) in names.enumerated() { control.insertSegment(withTitle: name, at: index, animated: false) }
        }
        control.selectedSegmentTintColor = fill
        let size = UIFontMetrics(forTextStyle: .subheadline).scaledValue(for: 15, compatibleWith: UITraitCollection(preferredContentSizeCategory: .extraLarge))
        control.setTitleTextAttributes([.font: UIFont.systemFont(ofSize: size, weight: .medium), .foregroundColor: UIColor.label], for: .normal)
        control.setTitleTextAttributes([.font: UIFont.systemFont(ofSize: size, weight: .semibold), .foregroundColor: ink], for: .selected)
        control.chosen = chosen
        if !control.held, control.selectedSegmentIndex != chosen { control.selectedSegmentIndex = chosen }
    }
    func sizeThatFits(_ proposal: ProposedViewSize, uiView: Control, context: Context) -> CGSize? {
        CGSize(width: proposal.width ?? uiView.intrinsicContentSize.width, height: height)
    }
}
