import SwiftUI

extension ReadStyle {
    static func make(_ settings: AppSettings, _ palette: Palette, note: NoteDocument? = nil) -> ReadStyle {
        var style = ReadStyle(palette: palette)
        style.size = settings.size
        style.lineHeight = settings.lineHeight
        style.font = settings.font
        style.imageMode = settings.imageAppearance
        style.svgMode = settings.svgAppearance
        style.breakEquations = settings.breakEquations
        style.plotsThemed = settings.plotAppearance == "theme"
        style.display = UITraitCollection.current.displayScale > 0 ? UITraitCollection.current.displayScale : 3
        if let note { style.asset = { [weak note] in WebPictures.asset($0) ?? note?.asset($0) } }
        return style
    }
}

/// The page a note is read on, in SwiftUI.
struct ReadPageView: UIViewRepresentable {
    let text: String
    let style: ReadStyle
    var widthPercent: Double = 90
    /// A sample: it does not scroll or answer.
    var still = false
    var insets = UIEdgeInsets.zero
    var place: Int?
    var folds: [String: Int] = [:]
    var centred = true
    var setUp: (ReadPage) -> Void = { _ in }

    final class Shown { var key = "", text = ""; var first = true }
    func makeCoordinator() -> Shown { Shown() }
    func makeUIView(context: Context) -> ReadPage {
        let page = ReadPage()
        page.scroll.isScrollEnabled = !still
        page.isUserInteractionEnabled = !still
        setUp(page)
        return page
    }
    func updateUIView(_ page: ReadPage, context: Context) {
        page.insets = insets
        page.centred = centred
        var style = style
        style.display = page.traitCollection.displayScale > 0 ? page.traitCollection.displayScale : style.display
        let key = "\(style.size)|\(style.lineHeight)|\(style.font)|\(style.palette.hashKey)|\(style.imageMode)|\(style.svgMode)|\(style.plotsThemed)|\(style.display)|\(widthPercent)|\(UserDefaults.standard.bool(forKey: "webImages"))"
        // The same words are the same storage, so this looks at them only after an edit.
        guard key != context.coordinator.key || text != context.coordinator.text else { return }
        (context.coordinator.key, context.coordinator.text) = (key, text)
        page.show(text, style: style, widthPercent: widthPercent, at: context.coordinator.first ? place : nil, folds: context.coordinator.first ? folds : page.folds)
        context.coordinator.first = false
    }
}
extension Palette { var hashKey: String { [surface, primary, text, low, high, link].map(\.hex).joined() } }
