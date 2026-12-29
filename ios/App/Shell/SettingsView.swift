import SwiftUI

/// Settings as tiles: each shows how it is set now, and opens its page.
struct SettingsView: View {
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        let columns = Array(repeating: GridItem(.flexible(), spacing: 12, alignment: .top), count: type.isAccessibilitySize ? 1 : 2)
        ScrollView {
            LazyVGrid(columns: columns, spacing: 12) {
                tile("Appearance", "\(settings.themeDocument?["name"] as? String ?? Palettes.name(settings.accent)), \(themeName)", height: 162) { looks } page: { AppearanceSettings() }
                tile("Reading", "\(ReadingSettings.name(settings.font)), \(Int(settings.size)) pt", height: 162) {
                    Text(verbatim: "Aa").font(Font(Fonts.font(settings.font, 52, weight: 700))).foregroundStyle((palette.heading ?? palette.primary).swiftUI).frame(height: 66)
                } page: { ReadingSettings() }
                tile("Writing", settings.formatButtons ? String(localized: "Buttons on") : String(localized: "Buttons off")) { icon("keyboard.fill") } page: { WritingSettings() }
                tile("Python", Python.shared.packages.isEmpty ? String(localized: "Runs in notes") : String(localized: "\(Python.shared.packages.filter(\.asked).count) packages")) { icon("apple.terminal.fill") } page: { PythonSettings() }
                tile("Files", settings.autosave ? String(localized: "Autosave on") : String(localized: "Autosave off")) { icon("folder.fill") } page: { FileSettings() }
                tile("Agent connection", agentStatus) { icon("point.3.connected.trianglepath.dotted") } page: { AgentSettings() }
                tile("Storage", String(localized: "On this device")) { icon("internaldrive.fill") } page: { StorageSettings() }
                tile("About", String(localized: "Version \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")")) { icon("info.circle.fill") } page: { AboutSettings() }
            }.padding(.horizontal, 16)
            Button { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } } label: {
                HStack(spacing: 14) {
                    icon("globe")
                    Text("Language").font(.headline).foregroundStyle(.primary)
                    Spacer()
                    Text(Locale.current.localizedString(forLanguageCode: Bundle.main.preferredLocalizations.first ?? "en") ?? "").font(.subheadline).foregroundStyle(.secondary)
                    Image(systemName: "arrow.up.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                }.padding(.horizontal, 18).padding(.vertical, 16).background(settings.card, in: .rect(cornerRadius: 28)).contentShape(.rect(cornerRadius: 28)).accessibilityElement(children: .combine)
            }.buttonStyle(TileStyle()).padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
        }
        .background(settings.ground.ignoresSafeArea())
        .navigationTitle("Settings")
        #if DEBUG
        .navigationDestination(isPresented: .constant(UserDefaults.standard.string(forKey: "page") != nil)) {
            switch UserDefaults.standard.string(forKey: "page") {
            case "theme": ThemeSettings().toolbar(.hidden, for: .tabBar)
            case "agent": AgentSettings().toolbar(.hidden, for: .tabBar)
            case "storage": StorageSettings().toolbar(.hidden, for: .tabBar)
            case "about": AboutSettings().toolbar(.hidden, for: .tabBar)
            case "appearance": AppearanceSettings().toolbar(.hidden, for: .tabBar)
            case "guide": GuidePage()
            case "writing": WritingSettings().toolbar(.hidden, for: .tabBar)
            case "python": PythonSettings().toolbar(.hidden, for: .tabBar)
            case "files": FileSettings().toolbar(.hidden, for: .tabBar)
            default: ReadingSettings().toolbar(.hidden, for: .tabBar)
            }
        }
        #endif
    }

    private var palette: Palette { settings.palette(settings.mode(dark: scheme == .dark)) }
    private var agentStatus: String { Agent.shared.pairing == nil ? String(localized: "Not set up") : Agent.shared.sharing ? String(localized: "Sharing on") : String(localized: "Off") }
    private var themeName: String {
        switch settings.theme { case "light": String(localized: "Light"); case "dark": String(localized: "Dark"); case "black": String(localized: "Black"); default: String(localized: "System") }
    }
    private func icon(_ name: String) -> some View { Image(systemName: name).font(.title2).foregroundStyle(.tint).frame(height: 28) }

    /// The three looks of the chosen colour, as little pages.
    private var looks: some View {
        HStack(spacing: 7) {
            ForEach([Palette.Mode.light, .dark, .black], id: \.self) { mode in
                MiniPage(look: Palettes.look(settings, mode)).frame(height: 66).clipShape(.rect(cornerRadius: 11, style: .continuous))
                    .overlay { RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(.primary.opacity(0.16), lineWidth: 0.7) }
            }
        }
    }

    private func tile<Top: View, Page: View>(_ name: LocalizedStringKey, _ state: String, height: CGFloat = 116, @ViewBuilder top: () -> Top, @ViewBuilder page: @escaping () -> Page) -> some View {
        NavigationLink { page().navigationTitle(name).navigationBarTitleDisplayMode(.inline).toolbar(.hidden, for: .tabBar) } label: { face(name, state, height, top) }.buttonStyle(TileStyle())
    }
    private func face<Top: View>(_ name: LocalizedStringKey, _ state: String, _ height: CGFloat, @ViewBuilder _ top: () -> Top) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            top()
            Spacer(minLength: 10)
            Text(name).font(.headline).foregroundStyle(.primary).lineLimit(1).minimumScaleFactor(0.8)
            Text(state).font(.subheadline).foregroundStyle(.secondary).lineLimit(1).minimumScaleFactor(0.8)
        }
        .padding(.horizontal, 18).padding(.vertical, 16)
        .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
        .background(settings.card, in: .rect(cornerRadius: 28))
        .contentShape(.rect(cornerRadius: 28))
        .accessibilityElement(children: .combine)
    }
}

/// A tile gives a little under the finger.
struct TileStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed ? 0.97 : 1).animation(.snappy(duration: 0.2), value: configuration.isPressed)
    }
}

enum Palettes {
    static func file(_ id: String) -> [String: Any]? {
        Bundle.main.url(forResource: id, withExtension: "json", subdirectory: "palettes").flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
    }
    static let all: [(id: String, name: String, colour: Colour)] = AppSettings.palettes.compactMap { id in
        file(id).map { (id, $0["name"] as? String ?? id, Colour(hex: $0["seed"] as? String) ?? .black) }
    }
    /// The other colour of the palettes with two, as bright as their seeds.
    static let second: [String: Colour] = ["fuchsia": Colour(0x6A4FE0), "marigold": Colour(0x1F74C4), "lagoon": Colour(0xE0447C), "blueprint": Colour(0x8CC8EE)]
    @MainActor private static var made: [String: Palette] = [:]
    /// The chosen colour in one mode, kept: the tiles show three at once.
    @MainActor static func look(_ settings: AppSettings, _ mode: Palette.Mode) -> Palette {
        let key = "\(settings.accent)|\(settings.customTheme)|\(mode)"
        if let known = made[key] { return known }
        let imported = settings.themeDocument
        let palette = Palette(theme: imported ?? file(settings.accent), accent: settings.accent, mode: mode, imported: imported != nil)
        if made.count > 60 { made = [:] }
        made[key] = palette
        return palette
    }
    static func name(_ id: String) -> String { all.first { $0.id == id }?.name ?? String(localized: "Your own color") }
}

/// A few lines of a real note, drawn by the reader itself.
struct SamplePage: View {
    static let note = """
    ### A square wave, term by term

    A signal with period $T$ and fundamental frequency $\\omega_0$ can be written as

    $$x(t) = a_0 + \\sum_{k=1}^{\\infty} (a_k \\cos k\\omega_0 t + b_k \\sin k\\omega_0 t)$$
    """
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        let palette = settings.palette(settings.mode(dark: scheme == .dark))
        ReadPageView(text: Self.note, style: ReadStyle.make(settings, palette), widthPercent: 100, still: true)
            .frame(height: 214).clipped().background(palette.surface.swiftUI).overlay { RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(.primary.opacity(0.1), lineWidth: 1) }.accessibilityHidden(true)
    }
}

struct AppearanceSettings: View {
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        @Bindable var settings = settings
        ThemedForm {
            Section {
                LookPicker()
                Toggle(isOn: Binding { settings.theme == "system" } set: { settings.theme = $0 ? "system" : settings.mode(dark: scheme == .dark).rawValue }) { Glyph("Automatic", "circle.lefthalf.filled") }
                Choice("Full screen", "arrow.up.left.and.arrow.down.right", $settings.fullscreenTheme, [("system", String(localized: "System")), ("light", String(localized: "Light")), ("dark", String(localized: "Dark")), ("black", String(localized: "Black"))])
            } footer: { Text("Automatic follows light and dark in iOS. Notes in full screen can have a look of their own.") }
            Section("Theme color") {
                PaletteGrid()
                ColorPicker(selection: Binding { Color(uiColor: (Colour(hex: settings.accent) ?? settings.palette(.light).primary).ui) } set: { picked in
                    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
                    UIColor(picked).getRed(&r, green: &g, blue: &b, alpha: nil)
                    settings.customTheme = ""
                    settings.accent = Colour(min(max(r, 0), 1), min(max(g, 0), 1), min(max(b, 0), 1)).hex
                }, supportsOpacity: false) { Glyph("Your own color", "eyedropper") }
                NavigationLink { ThemeSettings() } label: { LabeledContent { Text(settings.themeDocument?["name"] as? String ?? "") } label: { Glyph("Custom theme", "paintpalette") } }
            }
            Section { SamplePage().listRowInsets(EdgeInsets()) } header: { Text("Preview") }
            Section { Toggle(isOn: $settings.motion) { Glyph("Expressive motion", "wand.and.rays") } } footer: { Text("Off, pages and cards change without moving.") }
        }
    }
}

struct ReadingSettings: View {
    @State private var settings = AppSettings.shared
    static let fonts = [("Manrope", "Manrope"), ("system", "San Francisco"), ("serif", "Noto Serif"), ("mono", "JetBrains Mono")]
    static func name(_ id: String) -> String { fonts.first { $0.0 == id }?.1 ?? id }
    @State private var families = FontLibrary.families
    @State private var importing = false
    @State private var failed: String?
    private let pictures: [(String, String)] = [("original", String(localized: "Original (off)")), ("invert-dark", String(localized: "Invert in dark themes")), ("auto", String(localized: "Auto adapt to theme")), ("monochrome", String(localized: "Theme monochrome")), ("contrast", String(localized: "Separate from theme"))]
    var body: some View {
        @Bindable var settings = settings
        ThemedForm {
            Section { SamplePage().listRowInsets(EdgeInsets()) }
            Section("Reading font") { FontCards(families: families) { importing = true }.listRowInsets(EdgeInsets()) }
            Section("Page") {
                Amount(name: "Text size", value: "\(Int(settings.size)) pt", small: Image(systemName: "textformat.size.smaller"), large: Image(systemName: "textformat.size.larger"), to: $settings.size, range: 12...28, step: 1)
                Amount(name: "Reading width", value: "\(Int(settings.widthPercent))%", small: Image(systemName: "arrow.right.and.line.vertical.and.arrow.left"), large: Image(systemName: "arrow.left.and.line.vertical.and.arrow.right"), to: $settings.widthPercent, range: 50...150, step: 5)
                Amount(name: "Vertical spacing", value: String(format: "%.2f", settings.lineHeight), small: Image(systemName: "arrow.down.and.line.horizontal.and.arrow.up"), large: Image(systemName: "arrow.up.and.line.horizontal.and.arrow.down"), to: $settings.lineHeight, range: 1.15...2.2, step: 0.05)
            }
            Section { Toggle(isOn: $settings.restorePosition) { Glyph("Keep my place", "bookmark") } } footer: { Text("Notes open where you stopped reading.") }
            Section {
                Choice("Images", "photo", $settings.imageAppearance, pictures)
                Choice("Diagrams", "point.3.connected.trianglepath.dotted", $settings.svgAppearance, pictures)
                Choice("Python plots", "chart.xyaxis.line", $settings.plotAppearance, [("theme", String(localized: "In the theme’s colors")), ("original", String(localized: "Original (off)"))])
            } header: { Text("Images & diagrams") } footer: {
                Text("Auto adapts neutral ink and paper and keeps readable colors. Original files and PDF exports are unchanged.")
            }
            Section {
                Toggle(isOn: $settings.webPreviews) { Glyph("YouTube thumbnails", "play.rectangle") }
                Toggle(isOn: $settings.webImages) { Glyph("Web images", "globe") }
            } header: { Text("From the web") } footer: { Text("Downloaded when shown and kept on this device. Off, nothing is fetched.") }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.font]) { result in
            guard let url = try? result.get() else { return }
            do { settings.font = try FontLibrary.add(url); families = FontLibrary.families } catch { failed = error.localizedDescription }
        }
        .alert("Reze", isPresented: Binding { failed != nil } set: { if !$0 { failed = nil } }) { Button("OK") {} } message: { Text(failed ?? "") }
    }
}

struct WritingSettings: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        @Bindable var settings = settings
        ThemedForm {
            Section {
                Toggle(isOn: $settings.formatButtons) { Glyph("Formatting buttons", "bold") }
                Toggle(isOn: $settings.typewriterScroll) { Glyph("Typewriter scrolling", "text.aligncenter") }
                Toggle(isOn: $settings.lineNumbers) { Glyph("Line numbers in Source", "list.number") }
            } header: { Text("Editor") } footer: { Text("Typewriter scrolling keeps the line you write in the middle of the screen.") }
            Section("Checks") {
                Toggle(isOn: $settings.spellCheck) { Glyph("Spell check", "text.magnifyingglass") }
                Toggle(isOn: $settings.grammarCheck) { Glyph("Grammar check", "text.badge.checkmark") }
            }
            Section {
                Toggle(isOn: $settings.latexAutofix) { Glyph("Fix LaTeX on paste", "function") }
                Toggle(isOn: $settings.youtubeCards) { Glyph("YouTube links as cards", "play.rectangle") }
            } header: { Text("Pasting") } footer: { Text("Pasted text with broken LaTeX is repaired. Code, links and existing formulas stay as they are, and Undo brings the paste back.") }
        }
    }
}

struct FileSettings: View {
    @Environment(Router.self) private var router
    @State private var library = Library.shared
    @State private var choosing = false
    @State private var settings = AppSettings.shared
    var body: some View {
        @Bindable var settings = settings
        ThemedForm {
            Section { Toggle(isOn: $settings.autosave) { Glyph("Autosave", "arrow.triangle.2.circlepath") } } footer: { Text("Off, Reze keeps your changes as a draft and asks before it closes a note.") }
            Section {
                Button { choosing = true } label: { LabeledContent { Text(library.place?.lastPathComponent ?? "Reze") } label: { Glyph("New notes go to", "square.and.pencil") } }.buttonStyle(.plain)
                if library.place != nil { Button("Use Reze's own folder") { library.setPlace(nil) } }
            } footer: { Text("With a folder open in Files, new notes go into that folder.") }
            .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { if case .success(let url) = $0 { library.setPlace(url) } }
            Section { Choice("On startup", "power", $settings.startup, [("restore", String(localized: "Last note")), ("new", String(localized: "New note"))]) }
            Section { Button { if let url = Drafts.recover() { router.open(Library.shared.openNote(url)) } else { Library.shared.message = String(localized: "No deleted draft to recover") } } label: { Glyph("Recover last deleted draft", "arrow.uturn.backward") } } footer: { Text("Brings back changes you chose not to save, as a new note.") }
        }
    }
}
