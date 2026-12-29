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
    var query = "" { didSet { if query != oldValue { replaced = nil; look() } } }
    var replacement = ""
    var replacing = false
    static var options: (matchCase: Bool, wholeWord: Bool, regex: Bool) = (false, false, false)
    var matchCase = Finder.options.matchCase { didSet { Finder.options.matchCase = matchCase; look() } }
    var wholeWord = Finder.options.wholeWord { didSet { Finder.options.wholeWord = wholeWord; look() } }
    var regex = Finder.options.regex { didSet { Finder.options.regex = regex; look() } }
    private(set) var count = 0
    private(set) var at = 0
    /// How many Replace all just changed.
    private(set) var replaced: Int?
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
        let all = count
        keeper.replaceAll(pattern, replacement)
        (count, at) = keeper.find(pattern, near: nil)
        guard all > 0 else { return }
        replaced = all
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { [weak self] in self?.replaced = nil }
    }
}

/// The find bar: one sheet of glass over the keyboard with the words, how they
/// are looked for, and what takes their place.
struct FindBar: View {
    @Bindable var finder: Finder
    let writes: Bool
    /// Leaves Read for a page that can be written on.
    let write: () -> Void
    private enum Field { case find, replace }
    @FocusState private var focused: Field?
    /// Denser than a button's: words are read on it, over words.
    private var glass: Glass { .regular.tint(AppSettings.shared.surface.opacity(0.72)) }

    /// Its height, for the page to end above it.
    static func height(_ finder: Finder, writes: Bool) -> CGFloat { writes && finder.replacing ? 154 : 104 }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 2) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary).frame(width: 34).accessibilityHidden(true)
                TextField("Find in note", text: $finder.query).focused($focused, equals: .find).autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.search).onSubmit { finder.step(1); focused = .find }
                state
                button("chevron.up", "Previous match") { finder.step(-1) }.disabled(finder.count == 0)
                button("chevron.down", "Next match") { finder.step(1) }.disabled(finder.count == 0)
                button("xmark.circle.fill", "Close find") { finder.close() }.foregroundStyle(.secondary)
            }.frame(height: 50)
            if writes, finder.replacing {
                Divider().padding(.leading, 34)
                HStack(spacing: 8) {
                    Image(systemName: "arrow.turn.down.right").foregroundStyle(.secondary).frame(width: 34).padding(.trailing, -6).accessibilityHidden(true)
                    TextField("Replace with", text: $finder.replacement).focused($focused, equals: .replace).autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.done).onSubmit { finder.replaceOne(); focused = .replace }
                    Button("Replace") { finder.replaceOne() }.buttonStyle(ChipStyle(on: false)).disabled(finder.count == 0)
                    Button("All") { finder.replaceAll() }.buttonStyle(ChipStyle(on: true)).disabled(finder.count == 0).accessibilityLabel("Replace all")
                }.frame(height: 50).padding(.trailing, 6).transition(.opacity)
            }
            HStack(spacing: 8) {
                chip("Aa", "Match case", $finder.matchCase)
                chip("ab", "Whole word", bars: true, $finder.wholeWord)
                chip(".*", "Regular expression", $finder.regex)
                Spacer(minLength: 0)
                Button {
                    if writes { withAnimation(.snappy) { finder.replacing.toggle() }; focused = finder.replacing ? .replace : .find } else { finder.replacing = true; write() }
                } label: { HStack(spacing: 6) { Image(systemName: writes && finder.replacing ? "chevron.up" : "arrow.2.squarepath"); if !(writes && finder.replacing) { Text("Replace") } }.accessibilityElement().accessibilityLabel("Replace") }
                    .buttonStyle(ChipStyle(on: false)).accessibilityAddTraits(writes && finder.replacing ? .isSelected : [])
            }.frame(height: 40).padding(.horizontal, 6).padding(.bottom, 8)
        }
        .padding(.horizontal, 6).padding(.top, 2)
        .glassEffect(glass, in: .rect(cornerRadius: 28, style: .continuous))
        .buttonStyle(.plain).tint(AppSettings.shared.tint)
        .frame(maxWidth: 560).padding(.horizontal, 14).padding(.bottom, 8)
        .sensoryFeedback(.success, trigger: finder.replaced) { $1 != nil }
        .onAppear { focused = .find }
    }

    @ViewBuilder private var state: some View {
        if let done = finder.replaced { Text("\(done) replaced").font(.footnote).foregroundStyle(.tint).fixedSize() }
        else if !finder.query.isEmpty {
            Text(finder.count == 0 ? String(localized: "No matches") : "\(finder.at + 1)/\(finder.count)").font(.footnote).monospacedDigit().foregroundStyle(.secondary).fixedSize()
                .accessibilityLabel(finder.count == 0 ? Text("No matches") : Text("\(finder.at + 1) of \(finder.count)"))
        }
    }
    private func button(_ icon: String, _ name: LocalizedStringKey, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: icon).frame(width: 36, height: 44).contentShape(.rect) }.accessibilityLabel(name)
    }
    private func chip(_ sign: String, _ name: LocalizedStringKey, bars: Bool = false, _ on: Binding<Bool>) -> some View {
        Button { on.wrappedValue.toggle() } label: { Text(verbatim: sign).fontDesign(sign == ".*" ? .monospaced : .default).overlay(alignment: .bottom) { if bars { Bracket().stroke(style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round)).frame(height: 4).padding(.horizontal, -2).offset(y: 3) } }.frame(minWidth: 22) }
            .buttonStyle(ChipStyle(on: on.wrappedValue)).accessibilityLabel(name).accessibilityAddTraits(on.wrappedValue ? .isSelected : []).sensoryFeedback(.selection, trigger: on.wrappedValue)
            .contextMenu { Text(name) }
    }
}

/// The line under a whole word.
private struct Bracket: Shape {
    func path(in rect: CGRect) -> Path {
        Path { $0.move(to: CGPoint(x: rect.minX, y: rect.minY)); $0.addLine(to: CGPoint(x: rect.minX, y: rect.maxY)); $0.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY)); $0.addLine(to: CGPoint(x: rect.maxX, y: rect.minY)) }
    }
}

/// A small capsule on glass, filled while it is on.
struct ChipStyle: ButtonStyle {
    let on: Bool
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.subheadline.weight(.semibold)).lineLimit(1).fixedSize().padding(.horizontal, 12).frame(height: 34)
            .foregroundStyle(on ? AnyShapeStyle(AppSettings.shared.onTint) : AnyShapeStyle(.primary)).background(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary.opacity(0.08)), in: .capsule)
            .contentShape(.capsule).opacity(enabled ? configuration.isPressed ? 0.7 : 1 : 0.4)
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
