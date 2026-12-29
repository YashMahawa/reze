import SwiftUI
import UIKit

/// The text being written, and the shared core's edits on it.
@Observable
final class Writer {
    @ObservationIgnored weak var view: UITextView?
    @ObservationIgnored weak var keeper: LiveKeeper?
    /// Formats around the caret, for the lit buttons.
    var lit: Set<String> = []
    var writing = false
    var canUndo = false
    var canRedo = false
    /// The `/` or `[[` menu being typed in, and what it offers.
    var menu: Menu?
    var suggestions: [Suggestion] = []
    var listRoom: CGFloat = 240
    @ObservationIgnored var names: [(String, String)] = []
    var wantsPicture = false

    private func apply(_ value: Any?) {
        guard let view, let edit = value as? [String: Any], let start = edit["start"] as? Int, let end = edit["end"] as? Int, let text = edit["text"] as? String, let select = edit["select"] as? [Int], select.count == 2 else { return }
        replace(NSRange(location: start, length: end - start), text)
        view.selectedRange = NSRange(location: select[0], length: max(select[1] - select[0], 0))
        look()
    }
    /// One change the keyboard's undo knows about.
    func replace(_ range: NSRange, _ text: String) {
        guard let view, let from = view.position(from: view.beginningOfDocument, offset: range.location), let to = view.position(from: from, offset: range.length), let at = view.textRange(from: from, to: to) else { return }
        view.replace(at, withText: text)
    }

    func run(_ id: String) {
        guard let view else { return }
        let all: String = view.text, chosen = view.selectedRange
        var here: [String: Any] = ["text": all, "start": chosen.location, "end": NSMaxRange(chosen)]
        func edit(_ op: String, _ more: [String: Any] = [:]) { apply(Core.edit(op, here.merging(more) { $1 })) }
        switch id {
        case "bold": edit("toggle", ["marker": "**"])
        case "italic": edit("toggle", ["marker": "*"])
        case "strike": edit("toggle", ["marker": "~~"])
        case "highlight": edit("toggle", ["marker": "=="])
        case "inline_code": edit("toggle", ["marker": "`"])
        case "inline_math": edit("toggle", ["marker": "$"])
        case "link": edit("link")
        case "wikilink": edit("wikilink")
        case "list": edit("block", ["kind": "bullet"])
        case "numbered", "task", "quote": edit("block", ["kind": id])
        case "mathblock": edit("fence", ["kind": "maths"])
        case "callout": edit("fence", ["kind": "callout"])
        case "codeblock": edit("fence", ["kind": "code"])
        case "table", "divider":
            here["caret"] = NSMaxRange(chosen)
            edit("snippet", ["snippet": id == "table" ? "| Column | Column |\n| --- | --- |\n| \u{2038} |  |" : "---\n\u{2038}"])
        case "paragraph", "heading1", "heading2", "heading3":
            let level = id == "paragraph" ? 0 : Int(id.suffix(1))!
            let whole = all as NSString, range = whole.lineRange(for: NSRange(location: chosen.location, length: 0))
            let line = whole.substring(with: range).trimmingCharacters(in: .newlines)
            guard let next = Core.edit("heading", ["line": line, "level": level]) as? String else { return }
            replace(NSRange(location: range.location, length: (line as NSString).length), next)
            view.selectedRange = NSRange(location: range.location + (next as NSString).length, length: 0)
            look()
        case "image": wantsPicture = true
        case "undo": view.undoManager?.undo(); look()
        case "redo": view.undoManager?.redo(); look()
        default: break
        }
    }

    func look() {
        guard let view else { return }
        canUndo = view.undoManager?.canUndo ?? false
        canRedo = view.undoManager?.canRedo ?? false
        let all = view.text as NSString, chosen = view.selectedRange
        guard NSMaxRange(chosen) <= all.length else { return }
        // Only the lines touched: long notes stay quick.
        let lines = all.lineRange(for: chosen)
        guard lines.length < 20_000, let found = Core.edit("formats", ["text": all.substring(with: lines), "start": chosen.location - lines.location, "end": NSMaxRange(chosen) - lines.location]) as? [String: Any] else { lit = []; return }
        var now = Set(found.filter { ($0.value as? Bool) == true && $0.key != "heading" }.keys)
        if let level = found["heading"] as? Int, level > 0 { now.formUnion(["heading", "heading\(level)"]) }
        if now != lit { lit = now }
    }

    /// Lists go on at Enter, markers go at Backspace, pairs close. True when handled here.
    func typed(_ text: String, in range: NSRange) -> Bool {
        guard let view, view.markedTextRange == nil else { return false }
        let all = view.text as NSString
        if range.length == 0 { trigger(text, at: range.location, in: all) }
        let start = all.lineRange(for: NSRange(location: range.location, length: 0)).location
        let lineRange = all.lineRange(for: NSRange(location: range.location, length: 0))
        let line = all.substring(with: lineRange).trimmingCharacters(in: .newlines), caret = range.location - start
        if text == "\n", range.length == 0 {
            guard let reply = Core.edit("enter", ["line": line, "caret": caret]) as? [String: Any] else { return false }
            if let insert = reply["insert"] as? String { replace(range, insert); return true }
            guard let length = reply["replace"] as? Int, let with = reply["with"] as? String else { return false }
            replace(NSRange(location: start, length: length), with)
            return true
        }
        let after = all.substring(with: NSRange(location: range.location, length: NSMaxRange(lineRange) - range.location)).trimmingCharacters(in: .newlines)
        if text.isEmpty, range.length == 1, view.selectedRange.length == 0 {
            let at = caret + 1
            if at <= (line as NSString).length, let count = Core.edit("backspace", ["line": line, "caret": at]) as? Int, count > 0 {
                replace(NSRange(location: start + at - count, length: count), "")
                return true
            }
            let before = (line as NSString).substring(to: min(at, (line as NSString).length)), rest = (line as NSString).substring(from: min(at, (line as NSString).length))
            if let pair = Core.edit("backspacePair", ["before": before, "after": rest]) as? [Int], pair.count == 2, pair[0] + pair[1] > 1 {
                replace(NSRange(location: start + at - pair[0], length: pair[0] + pair[1]), "")
                return true
            }
            return false
        }
        if range.length == 0, text.count == 1, "([{\"'`*_$=~)]}".contains(text),
           let pair = Core.edit("typePair", ["typed": text, "before": all.substring(to: range.location), "after": after]) as? [String: Any],
           let back = pair["deleteBefore"] as? Int, let forward = pair["deleteAfter"] as? Int, let insert = pair["insert"] as? String, let at = pair["caret"] as? Int {
            replace(NSRange(location: range.location - back, length: back + forward), insert)
            view.selectedRange = NSRange(location: range.location - back + at, length: 0)
            return true
        }
        return false
    }
}

/// The formatting buttons, as one glass bar on the keyboard.
struct FormattingBar: View {
    let writer: Writer
    private static let more: [(String, LocalizedStringKey, String)] = [
        ("strike", "Strikethrough", "strikethrough"), ("highlight", "Highlight", "highlighter"), ("inline_code", "Inline code", "chevron.left.forwardslash.chevron.right"),
        ("wikilink", "Link to a note", "link.badge.plus"), ("quote", "Blockquote", "text.quote"), ("numbered", "Numbered list", "list.number"), ("inline_math", "Inline math", "function"),
        ("image", "Picture", "photo"), ("mathblock", "Maths block", "sum"), ("table", "Table", "tablecells"), ("callout", "Callout", "info.circle"), ("codeblock", "Code block", "curlybraces"), ("divider", "Divider", "minus"),
    ]
    var body: some View {
        HStack(spacing: 0) {
            Menu {
                Button("Heading 1") { writer.run("heading1") }
                Button("Heading 2") { writer.run("heading2") }
                Button("Heading 3") { writer.run("heading3") }
                Button("Paragraph") { writer.run("paragraph") }
            } label: { face("textformat.size", "heading") }.accessibilityLabel("Heading")
            button("bold", "Bold", "bold")
            button("italic", "Italic", "italic")
            button("list", "Bulleted list", "list.bullet")
            button("task", "Task", "checklist")
            button("link", "Link", "link")
            Menu {
                ForEach(Self.more, id: \.0) { id, name, icon in Button(name, systemImage: icon) { writer.run(id) } }
            } label: { face("plus", "") }.menuOrder(.fixed).accessibilityLabel("Insert")
        }
        .tint(.primary).buttonStyle(.plain)
        .padding(.horizontal, 6).frame(height: 48).frame(maxWidth: 520)
        .glassEffect(.regular.tint(AppSettings.shared.surface.opacity(0.6)).interactive(), in: .capsule)
    }
    private func button(_ id: String, _ name: LocalizedStringKey, _ icon: String) -> some View {
        Button { writer.run(id) } label: { face(icon, id) }.accessibilityLabel(name).accessibilityAddTraits(writer.lit.contains(id) ? .isSelected : [])
    }
    private func face(_ icon: String, _ id: String) -> some View {
        Image(systemName: icon).font(.system(size: 17, weight: .medium)).foregroundStyle(writer.lit.contains(id) ? AnyShapeStyle(AppSettings.shared.tint) : AnyShapeStyle(.primary))
            .frame(maxWidth: .infinity).frame(height: 40)
            .background { if writer.lit.contains(id) { Capsule().fill(.primary.opacity(0.08)) } }.contentShape(.rect)
    }
}
