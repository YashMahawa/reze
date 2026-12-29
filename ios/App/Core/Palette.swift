import UIKit

/// The colours a note is drawn in: a palette's roles, and those Reze derives
/// from them. The rules are Android's (`StudyPalette.kt`), so a note looks the
/// same on both.
struct Palette: Equatable {
    var dark: Bool
    var primary, onPrimary, primaryContainer, onPrimaryContainer: Colour
    var secondary, secondaryContainer, onSecondaryContainer: Colour
    var tertiary, tertiaryContainer, onTertiaryContainer: Colour
    var error: Colour
    var surface, low, container, high, highest: Colour
    var text, muted, outline, outlineVariant: Colour
    // Derived.
    var heading: Colour?
    var link, codeBg, codeText, codeBody, codeHead, codeLine, codeHeadText, codeLabel: Colour
    var codeRing: Colour?
    var syntax: [Colour] = [], pageSyntax: [Colour] = []
    var outputFill, outputText, outputLabel, errorFill, errorText: Colour
    var rowLine, selection, find, findCurrent: Colour

    enum Mode: String { case light, dark, black }

    static let seeds = ["red": 0xc42424, "blue": 0x386aaf, "green": 0x386a57, "violet": 0x7255a5, "rose": 0xa34569, "amber": 0x996300]

    /// `theme` is a palette or theme file; `imported` one of the user's own.
    init(theme: [String: Any]?, accent: String, mode: Mode, imported: Bool = false) {
        dark = mode != .light
        let isDark = dark
        let seed = Colour(hex: accent)?.rgb ?? Self.seeds[accent] ?? Colour(hex: theme?["seed"] as? String)?.rgb ?? Self.seeds["red"]!
        let r = ((Core.json("seedRoles", ["seed": seed, "dark": dark]) as? [Int]) ?? []).map { Colour($0) }
        func role(_ index: Int) -> Colour { r.indices.contains(index) ? r[index] : isDark ? .white : .black }
        primary = role(0); onPrimary = role(1); primaryContainer = role(2); onPrimaryContainer = role(3)
        secondary = role(5); secondaryContainer = role(7); onSecondaryContainer = role(8)
        tertiary = role(9); tertiaryContainer = role(11); onTertiaryContainer = role(12)
        surface = role(15); text = role(16); muted = role(18); error = role(22)
        outline = role(26); outlineVariant = role(27)
        container = role(31); high = role(32); highest = role(33); low = role(34)

        if mode == .black {
            surface = .black; low = Colour(0x0f0f0f); container = low; high = Colour(0x212121); highest = high
            text = Colour(0xd6d6d6); muted = Colour(0xadadad); outlineVariant = Colour(0x484848)
        }

        let variants = theme?["variants"] as? [String: Any]
        func variant(_ name: String) -> [String: Any]? { (variants?[name] as? [String: Any])?["colors"] as? [String: Any] }
        let roles = variant(mode.rawValue) ?? (mode == .black ? variant("dark") : nil)
        func named(_ name: String) -> Colour? { Colour(hex: roles?[name] as? String) }
        if variant(mode.rawValue) != nil {
            // Asked for, but never unreadable.
            surface = named("surface") ?? surface
            var newLow = named("surface-low") ?? low, newHigh = named("surface-high") ?? high
            let extremes = [Colour(0x111111), Colour(0xf9f9f9)]
            func readable(_ c: Colour, _ on: [Colour]) -> Colour {
                on.allSatisfy { c.contrast($0) >= 4.5 } ? c
                    : extremes.max { a, b in on.map(a.contrast).min()! < on.map(b.contrast).min()! }!
            }
            let page = surface
            if extremes.map({ c in [page, newLow, newHigh].map(c.contrast).min()! }).max()! < 4.5 { newLow = page; newHigh = page }
            let grounds = [surface, newLow, newHigh]
            let wanted = named("primary") ?? primary
            primary = wanted.contrast(surface) >= 4.5 && grounds.allSatisfy { wanted.contrast($0) >= 3 } ? wanted : readable(wanted, grounds)
            onPrimary = readable(named("on-primary") ?? onPrimary, [primary])
            primaryContainer = named("primary-container") ?? primaryContainer
            onPrimaryContainer = readable(named("on-primary-container") ?? onPrimaryContainer, [primaryContainer])
            text = readable(named("text") ?? text, grounds)
            muted = readable(named("muted") ?? muted, grounds)
            outlineVariant = named("outline") ?? outlineVariant
            (low, container, high, highest) = (newLow, newLow, newHigh, newHigh)
        }
        if theme != nil, !imported {
            let tonal = high.mixed(primary, dark ? 0.12 : 0.1)
            secondaryContainer = tonal.standingOut(primary, [surface, low], 1.3)
            onSecondaryContainer = text
            outlineVariant = outlineVariant.standingOut(primary, [surface, low], 1.55)
        }

        func own(_ name: String) -> Colour? { imported ? named(name) : nil }
        let paper = surface
        func onPaper(_ name: String) -> Colour? { named(name).flatMap { $0.contrast(paper) >= 4.5 ? $0 : nil } }
        heading = onPaper("heading")
        link = onPaper("link") ?? primary
        codeBody = own("code-bg") ?? low
        codeText = (named("code-text") ?? text).legible(on: codeBody)
        codeHead = own("code-header-bg") ?? own("code-bg")?.mixed(codeText, 0.07) ?? high
        codeBg = named("code-bg") ?? (!dark ? high : mode == .black ? low : Colour(paper.r * 0.86, paper.g * 0.86, paper.b * 0.86))
        codeRing = own("code-border")
        codeLine = own("code-border") ?? outlineVariant.alpha(0.8)
        codeHeadText = (own("code-header-text") ?? text).legible(on: codeHead)
        codeLabel = (own("code-header-text") ?? muted).legible(on: codeHead)
        outputFill = codeBody.mixed(codeHead, 0.5)
        outputText = codeText.legible(on: outputFill)
        outputLabel = muted.legible(on: outputFill)
        let red = codeBody.contrast(.black) > codeBody.contrast(.white) ? Colour(0xba1a1a) : Colour(0xffb4ab)
        errorFill = codeBody.mixed(red, 0.12)
        errorText = red.legible(on: errorFill)
        rowLine = outlineVariant.alpha(0.8)
        let (accentInk, words) = (primary, text)
        let tint = stride(from: 10, through: 3, by: -1).map { Double($0) * 0.04 }
            .first { words.mixed(accentInk, $0).contrast(paper.mixed(accentInk, $0)) >= 4.5 } ?? 0.12
        selection = primary.alpha(tint)
        find = tertiary.alpha(0.32)
        findCurrent = primary.alpha(0.42)
        syntax = Self.syntax(on: codeBody, muted)
        pageSyntax = Self.syntax(on: paper, muted)
    }

    /// The shared lexer's token colours (keyword, string, number, function,
    /// built-in, type, comment), readable on `ground`.
    private static func syntax(on ground: Colour, _ muted: Colour) -> [Colour] {
        let kinds = ground.contrast(.black) <= ground.contrast(.white)
            ? [0xd3b6ff, 0xa6dba8, 0xf3c886, 0x9ccbff, 0x82dbd3, 0xffbe96] : [0x6e35ad, 0x24703a, 0x855400, 0x1b5aa3, 0x006b66, 0x9a4510]
        return (kinds.map { Colour($0) } + [muted]).map { $0.legible(on: ground) }
    }

    /// Callout accents, by the desktop's families.
    func callout(_ kind: String) -> Colour {
        switch kind {
        case "tip", "hint", "success", "check", "done": Colour(dark ? 0x39aa7a : 0x1b6948)
        case "warning", "caution", "attention": Colour(dark ? 0xd49a3d : 0x7d520d)
        case "error", "danger", "failure", "fail", "missing", "bug": Colour(dark ? 0xdf6f72 : 0xa52b30)
        case "example", "abstract", "summary", "tldr": Colour(dark ? 0xad8be3 : 0x6b3998)
        case "answer", "solution", "quote", "cite": primary
        default: Colour(dark ? 0x65a7e6 : 0x245d92)
        }
    }

    /// The callout kinds' SF Symbols, as close as iOS has to the shared icons.
    static func calloutSymbol(_ kind: String) -> String {
        switch kind {
        case "tip", "hint": "lightbulb"
        case "warning", "caution", "attention": "exclamationmark.triangle"
        case "error", "danger", "failure", "fail", "missing", "bug": "exclamationmark.circle"
        case "success", "check", "done", "answer", "solution": "checkmark.circle"
        case "question", "faq", "help": "questionmark.circle"
        case "example": "list.bullet.rectangle"
        case "quote", "cite": "quote.opening"
        case "abstract", "summary", "tldr": "doc.text"
        default: "info.circle"
        }
    }
}
