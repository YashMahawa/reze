import SwiftUI
import UIKit

/// What Find looks for: the words as typed, else as text copied from a note.
struct FindPattern {
    let exact: NSRegularExpression, pasted: NSRegularExpression?
    let query: String, matchCase: Bool, wholeWord: Bool, regex: Bool

    init?(_ query: String, matchCase: Bool, wholeWord: Bool, regex: Bool) {
        guard !query.isEmpty else { return nil }
        let options: NSRegularExpression.Options = matchCase ? [] : .caseInsensitive
        func made(_ pattern: String) -> NSRegularExpression? {
            try? NSRegularExpression(pattern: wholeWord ? "(?<![\\p{L}\\p{N}_])(?:\(pattern))(?![\\p{L}\\p{N}_])" : pattern, options: options)
        }
        guard let exact = made(regex ? query : NSRegularExpression.escapedPattern(for: query)) else { return nil }
        self.exact = exact
        pasted = regex || query.count > 4000 ? nil : (Core.json("pastedPattern", ["term": query]) as? String).flatMap(made)
        (self.query, self.matchCase, self.wholeWord, self.regex) = (query, matchCase, wholeWord, regex)
    }
    func matches(_ text: String) -> [NSRange] {
        let whole = NSRange(location: 0, length: (text as NSString).length)
        func all(_ pattern: NSRegularExpression) -> [NSRange] {
            var out: [NSRange] = []
            pattern.enumerateMatches(in: text, range: whole) { found, _, stop in
                if let range = found?.range, range.length > 0 { out.append(range) }
                if out.count >= 10_000 { stop.pointee = true }
            }
            return out
        }
        let found = all(exact)
        return found.isEmpty ? pasted.map(all) ?? [] : found
    }
    /// What a match becomes: `with` as typed, or with $1 groups when finding by regex.
    func replacement(_ matched: String, _ with: String) -> String {
        guard regex else { return with }
        return exact.stringByReplacingMatches(in: matched, range: NSRange(location: 0, length: (matched as NSString).length), withTemplate: with)
    }
}

/// Find in the open note, whichever way it is shown.
@Observable
final class Finder {
    var shown = false
    var query = "" { didSet { if query != oldValue { look() } } }
    var replacement = ""
    var replacing = false
    static var options: (matchCase: Bool, wholeWord: Bool, regex: Bool) = (false, false, false)
    var matchCase = Finder.options.matchCase { didSet { Finder.options.matchCase = matchCase; look() } }
    var wholeWord = Finder.options.wholeWord { didSet { Finder.options.wholeWord = wholeWord; look() } }
    var regex = Finder.options.regex { didSet { Finder.options.regex = regex; look() } }
    private(set) var count = 0
    private(set) var at = 0
    @ObservationIgnored weak var page: ReadPage?
    @ObservationIgnored weak var keeper: LiveKeeper?
    @ObservationIgnored var reading = true

    var pattern: FindPattern? { FindPattern(query, matchCase: matchCase, wholeWord: wholeWord, regex: regex) }

    /// Looks again: the words, the options, the mode or the note changed.
    func look() {
        guard shown else { return }
        if reading {
            page?.onHits = { [weak self] count, at in self?.count = count; self?.at = at }
            page?.find(pattern)
        } else if let keeper { (count, at) = keeper.find(pattern, near: nil) }
    }
    func step(_ by: Int) {
        guard count > 0 else { return }
        at = (at + by + count) % count
        if reading { page?.show(hit: at) } else { keeper?.show(match: at) }
    }
    func open() { shown = true; look() }
    func close() {
        shown = false
        page?.find(nil)
        _ = keeper?.find(nil, near: nil)
        count = 0
    }
    func replaceOne() {
        guard !reading, let keeper, let pattern, count > 0 else { return }
        keeper.replace(at, pattern, replacement)
        (count, at) = keeper.find(pattern, near: at)
    }
    func replaceAll() {
        guard !reading, let keeper, let pattern else { return }
        keeper.replaceAll(pattern, replacement)
        (count, at) = keeper.find(pattern, near: nil)
    }
}

/// The find bar: one glass field over the keyboard, and a second for the replacement.
struct FindBar: View {
    @Bindable var finder: Finder
    let writes: Bool
    @FocusState private var focused: Bool
    /// Denser than a button's: words are read on it, over words.
    private var glass: Glass { .regular.tint(AppSettings.shared.surface.opacity(0.72)).interactive() }
    var body: some View {
        VStack(spacing: 8) {
            if writes, finder.replacing {
                HStack(spacing: 8) {
                    TextField("Replace with", text: $finder.replacement).autocorrectionDisabled().textInputAutocapitalization(.never)
                    Button("Replace") { finder.replaceOne() }.disabled(finder.count == 0)
                    Button("All") { finder.replaceAll() }.disabled(finder.count == 0)
                }
                .font(.body).padding(.horizontal, 18).frame(height: 48).glassEffect(glass, in: .capsule)
            }
            HStack(spacing: 8) {
                HStack(spacing: 6) {
                    Menu {
                        Toggle("Match case", isOn: $finder.matchCase)
                        Toggle("Whole word", isOn: $finder.wholeWord)
                        Toggle("Regular expression", isOn: $finder.regex)
                        if writes { Divider(); Toggle("Replace", isOn: $finder.replacing) }
                    } label: { Image(systemName: "magnifyingglass").foregroundStyle(finder.matchCase || finder.wholeWord || finder.regex ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary)).frame(width: 34, height: 44).contentShape(.rect) }
                        .accessibilityLabel("Find options")
                    TextField("Find in note", text: $finder.query).focused($focused).autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.search).onSubmit { finder.step(1); focused = true }
                    if !finder.query.isEmpty {
                        Text(finder.count == 0 ? "0" : "\(finder.at + 1)/\(finder.count)").font(.footnote).monospacedDigit().foregroundStyle(.secondary).fixedSize()
                            .accessibilityLabel(finder.count == 0 ? Text("No matches") : Text("\(finder.at + 1) of \(finder.count)"))
                    }
                    Button { finder.step(-1) } label: { Image(systemName: "chevron.up").frame(width: 32, height: 44).contentShape(.rect) }.disabled(finder.count == 0).accessibilityLabel("Previous match")
                    Button { finder.step(1) } label: { Image(systemName: "chevron.down").frame(width: 32, height: 44).contentShape(.rect) }.disabled(finder.count == 0).accessibilityLabel("Next match")
                }
                .padding(.leading, 6).padding(.trailing, 8).frame(height: 48).glassEffect(glass, in: .capsule)
                Button { finder.close() } label: { Image(systemName: "xmark").font(.system(size: 17, weight: .semibold)).frame(width: 48, height: 48).contentShape(.circle) }
                    .glassEffect(.regular.interactive(), in: .circle).accessibilityLabel("Close find")
            }
        }
        .buttonStyle(.plain).tint(AppSettings.shared.tint)
        .frame(maxWidth: 560).padding(.horizontal, 14).padding(.bottom, 8)
        .onAppear { focused = true }
    }
}

// MARK: In the editor

extension LiveKeeper {
    /// Marks every match and goes to the one at or after `near`, or after the page's top.
    func find(_ pattern: FindPattern?, near: Int?) -> (Int, Int) {
        let found = pattern?.matches(view.text) ?? []
        view.manager.marks = found
        guard !found.isEmpty else { view.manager.mark = nil; run(); view.setNeedsDisplay(); return (0, 0) }
        let from = view.isFirstResponder ? view.selectedRange.location : topPlace()
        let at = min(near ?? found.firstIndex { $0.location >= from } ?? 0, found.count - 1)
        show(match: at)
        return (found.count, at)
    }
    func show(match at: Int) {
        guard view.manager.marks.indices.contains(at) else { return }
        view.manager.mark = view.manager.marks[at]
        view.setNeedsDisplay()
        run()
        reveal = view.manager.marks[at].location
    }
    func replace(_ at: Int, _ pattern: FindPattern, _ with: String) {
        guard view.manager.marks.indices.contains(at) else { return }
        let range = view.manager.marks[at]
        writer.replace(range, pattern.replacement((view.text as NSString).substring(with: range), with))
    }
    /// All of them as one step for undo.
    func replaceAll(_ pattern: FindPattern, _ with: String) {
        let text = view.text as NSString, found = pattern.matches(view.text)
        guard let first = found.first, let last = found.last else { return }
        let whole = NSRange(location: first.location, length: NSMaxRange(last) - first.location)
        var out = "", from = first.location
        for range in found {
            out += text.substring(with: NSRange(location: from, length: range.location - from)) + pattern.replacement(text.substring(with: range), with)
            from = NSMaxRange(range)
        }
        writer.replace(whole, out)
    }
}
