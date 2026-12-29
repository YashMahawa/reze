import SwiftUI

/// The note's Markdown as it is written.
struct SourceEditor: UIViewRepresentable {
    let note: NoteDocument
    let palette: Palette
    let insets: UIEdgeInsets
    let writer: Writer

    final class Keeper: NSObject, UITextViewDelegate {
        let note: NoteDocument
        let writer: Writer
        var revision: Int
        init(_ note: NoteDocument, _ writer: Writer) { self.note = note; self.writer = writer; revision = note.revision }
        func textViewDidChange(_ view: UITextView) { note.edited(view.text); writer.look() }
        func textViewDidChangeSelection(_ view: UITextView) { if view.isFirstResponder { writer.look() } }
        func textViewDidBeginEditing(_ view: UITextView) { writer.writing = true; writer.look() }
        func textViewDidEndEditing(_ view: UITextView) { writer.writing = false }
        func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool { !writer.typed(text, in: range) }
        func scrollViewDidScroll(_ scroll: UIScrollView) {
            guard scroll.isDragging || scroll.isDecelerating, let view = scroll as? UITextView else { return }
            let point = CGPoint(x: view.textContainerInset.left + 4, y: scroll.contentOffset.y + scroll.adjustedContentInset.top + 4)
            if let at = view.closestPosition(to: point) { note.place = view.offset(from: view.beginningOfDocument, to: at) }
        }
    }
    func makeCoordinator() -> Keeper { Keeper(note, writer) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView(usingTextLayoutManager: false)
        view.contentInsetAdjustmentBehavior = .never
        view.alwaysBounceVertical = true
        view.topEdgeEffect.style = .soft
        view.keyboardDismissMode = .interactive
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.autocapitalizationType = .sentences
        view.textContainerInset = UIEdgeInsets(top: 0, left: 15, bottom: 0, right: 15)
        view.layoutManager.allowsNonContiguousLayout = true
        view.text = note.text
        view.delegate = context.coordinator
        writer.view = view
        let place = min(note.place, (note.text as NSString).length)
        view.selectedRange = NSRange(location: place, length: 0)
        DispatchQueue.main.async {
            guard place > 0, let at = view.position(from: view.beginningOfDocument, offset: place) else { return }
            view.contentOffset.y = view.caretRect(for: at).minY - view.contentInset.top
        }
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-type") { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { view.becomeFirstResponder() } }
        #endif
        return view
    }
    func updateUIView(_ view: UITextView, context: Context) {
        let settings = AppSettings.shared
        view.backgroundColor = palette.surface.ui
        view.textColor = palette.text.ui
        view.font = Fonts.ui("mono", settings.size)
        view.spellCheckingType = settings.spellCheck ? .yes : .no
        view.autocorrectionType = settings.spellCheck ? .default : .no
        if view.contentInset != insets { view.contentInset = insets; view.verticalScrollIndicatorInsets = insets }
        if context.coordinator.revision != note.revision {
            context.coordinator.revision = note.revision
            let chosen = view.selectedRange
            view.text = note.text
            view.selectedRange = NSRange(location: min(chosen.location, (note.text as NSString).length), length: 0)
        }
    }
}
