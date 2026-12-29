import SwiftUI
import UIKit

/// The app's settings, as Android's: the same names, choices and defaults.
@Observable
final class AppSettings {
    static let shared = AppSettings()
    @ObservationIgnored private let store = UserDefaults.standard

    var theme: String { didSet { store.set(theme, forKey: "theme") } }
    var fullscreenTheme: String { didSet { store.set(fullscreenTheme, forKey: "fullscreenTheme") } }
    var accent: String { didSet { store.set(accent, forKey: "accent") } }
    var motion: Bool { didSet { store.set(motion, forKey: "motion") } }
    var font: String { didSet { store.set(font, forKey: "font") } }
    var size: Double { didSet { store.set(size, forKey: "size") } }
    var lineHeight: Double { didSet { store.set(lineHeight, forKey: "lineHeight") } }
    var widthPercent: Double { didSet { store.set(widthPercent, forKey: "widthPercent") } }
    var restorePosition: Bool { didSet { store.set(restorePosition, forKey: "restorePosition") } }
    var imageAppearance: String { didSet { store.set(imageAppearance, forKey: "imageAppearance") } }
    var svgAppearance: String { didSet { store.set(svgAppearance, forKey: "svgAppearance") } }
    var breakEquations: Bool { didSet { store.set(breakEquations, forKey: "breakEquations") } }
    var webImages: Bool { didSet { store.set(webImages, forKey: "webImages") } }
    var startup: String { didSet { store.set(startup, forKey: "startup") } }
    var autosave: Bool { didSet { store.set(autosave, forKey: "autosave") } }
    var centreLock: Bool { didSet { store.set(centreLock, forKey: "centerLock") } }
    var formatButtons: Bool { didSet { store.set(formatButtons, forKey: "formatButtons") } }
    var typewriterScroll: Bool { didSet { store.set(typewriterScroll, forKey: "typewriterScroll") } }
    var lineNumbers: Bool { didSet { store.set(lineNumbers, forKey: "lineNumbers") } }
    var spellCheck: Bool { didSet { store.set(spellCheck, forKey: "spellCheck") } }
    var grammarCheck: Bool { didSet { store.set(grammarCheck, forKey: "grammarCheck") } }
    var youtubeCards: Bool { didSet { store.set(youtubeCards, forKey: "youtubeCards") } }
    var latexAutofix: Bool { didSet { store.set(latexAutofix, forKey: "latexAutofix") } }
    var plotAppearance: String { didSet { store.set(plotAppearance, forKey: "plotAppearance") } }
    var webPreviews: Bool { didSet { store.set(webPreviews, forKey: "webPreviews") } }
    var savedThemes: [Themes.Saved] { didSet { store.set(try? JSONEncoder().encode(savedThemes), forKey: "savedThemes") } }
    /// The reader's changes to a theme's pattern; empty or below zero is the theme's own.
    var patternKind: String { didSet { store.set(patternKind, forKey: "patternKind") } }
    var patternOpacity: Double { didSet { store.set(patternOpacity, forKey: "patternOpacity") } }
    var patternSize: Double { didSet { store.set(patternSize, forKey: "patternSize") } }
    var patternSpacing: Double { didSet { store.set(patternSpacing, forKey: "patternSpacing") } }
    func clearPattern() { patternKind = ""; patternOpacity = -1; patternSize = 0; patternSpacing = 0 }
    /// The imported theme in use, or "".
    var customTheme: String { didSet { store.set(customTheme, forKey: "customTheme") } }
    var pdf: [String: Any] { didSet { store.set(pdf, forKey: "pdf") } }

    private init() {
        let d = UserDefaults.standard
        func text(_ key: String, _ own: String) -> String { d.string(forKey: key) ?? own }
        func flag(_ key: String, _ own: Bool) -> Bool { d.object(forKey: key) as? Bool ?? own }
        func number(_ key: String, _ own: Double) -> Double { d.object(forKey: key) as? Double ?? own }
        theme = text("theme", "system"); fullscreenTheme = text("fullscreenTheme", "system"); accent = text("accent", "red")
        motion = flag("motion", true); font = text("font", "Manrope"); size = number("size", 15); lineHeight = number("lineHeight", 1.65)
        widthPercent = number("widthPercent", 90); restorePosition = flag("restorePosition", true)
        imageAppearance = text("imageAppearance", "auto"); svgAppearance = text("svgAppearance", "auto"); breakEquations = flag("breakEquations", false)
        webImages = flag("webImages", true); startup = text("startup", "restore"); autosave = flag("autosave", true)
        centreLock = store.object(forKey: "centerLock") as? Bool ?? true
        formatButtons = flag("formatButtons", true); typewriterScroll = flag("typewriterScroll", false); lineNumbers = flag("lineNumbers", true)
        spellCheck = flag("spellCheck", false); grammarCheck = flag("grammarCheck", false); youtubeCards = flag("youtubeCards", true)
        latexAutofix = flag("latexAutofix", false); customTheme = text("customTheme", "")
        plotAppearance = text("plotAppearance", "theme")
        webPreviews = flag("webPreviews", true)
        savedThemes = d.data(forKey: "savedThemes").flatMap { try? JSONDecoder().decode([Themes.Saved].self, from: $0) } ?? []
        patternKind = text("patternKind", ""); patternOpacity = number("patternOpacity", -1); patternSize = number("patternSize", 0); patternSpacing = number("patternSpacing", 0)
        pdf = d.dictionary(forKey: "pdf") ?? ["pageSize": "a4", "margin": 14, "fontSize": 10.5, "lineHeight": 1.5, "paragraphSpacing": 0.65,
                                              "fontFamily": "Manrope", "pageNumbers": true, "themed": false]
    }

    // MARK: Colours

    /// The palettes Reze ships, in the order Settings shows them.
    static let palettes = ["red", "fuchsia", "marigold", "violet", "blue", "green", "lagoon", "blueprint"]

    @ObservationIgnored private var made: (key: String, palette: Palette)?

    func mode(dark: Bool, fullscreen: Bool = false) -> Palette.Mode {
        switch fullscreen ? fullscreenTheme : theme {
        case "light": .light
        case "dark": .dark
        case "black": .black
        default: dark ? .dark : .light
        }
    }

    @ObservationIgnored private var read: (id: String, theme: [String: Any]?)?
    /// The custom theme in use.
    var themeDocument: [String: Any]? {
        let id = customTheme
        if id.isEmpty { return nil }
        if let read, read.id == id { return read.theme }
        let theme = Themes.document(id)
        read = (id, theme)
        return theme
    }

    func palette(_ mode: Palette.Mode) -> Palette {
        let key = "\(accent)|\(mode)|\(customTheme)"
        if let made, made.key == key { return made.palette }
        var document: [String: Any]?
        let imported = !customTheme.isEmpty
        if imported { document = themeDocument }
        if document == nil, let url = Bundle.main.url(forResource: accent, withExtension: "json", subdirectory: "palettes") {
            document = (try? Data(contentsOf: url)).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        }
        let palette = Palette(theme: document, accent: accent, mode: mode, imported: imported)
        made = (key, palette)
        return palette
    }

    /// The app's one accent: the palette's own colour in light and dark.
    var tint: Color {
        Color(uiColor: UIColor { [self] traits in palette(mode(dark: traits.userInterfaceStyle == .dark)).primary.ui })
    }
    /// The page's own colour, for glass that words are read on.
    var surface: Color { Color(uiColor: UIColor { [self] traits in palette(mode(dark: traits.userInterfaceStyle == .dark)).surface.ui }) }
    var scheme: ColorScheme? { theme == "system" ? nil : theme == "light" ? .light : .dark }
}

/// Themes the user imported, kept by the shared theme library.
enum Themes {
    static let folder: String = {
        let dir = URL.applicationSupportDirectory.appending(path: "themes")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.path
    }()
    static func document(_ id: String) -> [String: Any]? {
        if id.hasPrefix("preset:") { return preset(id) }
        return loaded(id)
    }
    private static func loaded(_ id: String) -> [String: Any]? {
        (Core.json("themeLibrary", ["request": ["op": "load", "root": folder, "id": id]]) as? [String: Any])?["theme"] as? [String: Any]
    }
}
