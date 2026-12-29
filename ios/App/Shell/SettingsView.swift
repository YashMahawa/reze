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
                tile("Appearance", "\(Palettes.name(settings.accent)), \(themeName)", height: 162) { looks } page: { AppearanceSettings() }
                tile("Reading", "\(ReadingSettings.name(settings.font)), \(Int(settings.size)) pt", height: 162) {
                    Text(verbatim: "Aa").font(Font(Fonts.font(settings.font, 52, weight: 700))).foregroundStyle((palette.heading ?? palette.primary).swiftUI).frame(height: 66)
                } page: { ReadingSettings() }
                tile("Writing", settings.formatButtons ? String(localized: "Buttons on") : String(localized: "Buttons off")) { icon("keyboard.fill") } page: { WritingSettings() }
                tile("Files", settings.autosave ? String(localized: "Autosave on") : String(localized: "Autosave off")) { icon("folder.fill") } page: { FileSettings() }
                Button { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } } label: {
                    face("Language", Locale.current.localizedString(forLanguageCode: Bundle.main.preferredLocalizations.first ?? "en") ?? "", 116) { icon("globe") }
                }.buttonStyle(TileStyle())
            }.padding(.horizontal, 16).padding(.bottom, 24)
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle("Settings")
    }

    private var palette: Palette { settings.palette(settings.mode(dark: scheme == .dark)) }
    private var themeName: String {
        switch settings.theme { case "light": String(localized: "Light"); case "dark": String(localized: "Dark"); case "black": String(localized: "Black"); default: String(localized: "System") }
    }
    private func icon(_ name: String) -> some View { Image(systemName: name).font(.title2).foregroundStyle(.tint).frame(height: 28) }

    /// The three looks of the chosen colour, as little pages.
    private var looks: some View {
        HStack(spacing: 7) {
            ForEach([Palette.Mode.light, .dark, .black], id: \.self) { mode in
                let look = Palettes.look(settings, mode)
                VStack(alignment: .leading, spacing: 5) {
                    Capsule().fill((look.heading ?? look.primary).swiftUI).frame(height: 5).padding(.trailing, 8)
                    ForEach(0..<3) { Capsule().fill(look.muted.swiftUI.opacity(0.45)).frame(height: 3).padding(.trailing, $0 == 2 ? 14 : 0) }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 7).padding(.top, 10).frame(height: 66).frame(maxWidth: .infinity)
                .background(look.surface.swiftUI, in: .rect(cornerRadius: 11))
                .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(.primary.opacity(0.16), lineWidth: 0.7) }
            }
        }
    }

    private func tile<Top: View, Page: View>(_ name: LocalizedStringKey, _ state: String, height: CGFloat = 116, @ViewBuilder top: () -> Top, @ViewBuilder page: @escaping () -> Page) -> some View {
        NavigationLink { page().navigationTitle(name).navigationBarTitleDisplayMode(.inline) } label: { face(name, state, height, top) }.buttonStyle(TileStyle())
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
        .background(Color(uiColor: .secondarySystemGroupedBackground), in: .rect(cornerRadius: 28))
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

struct ThemePicker: View {
    @Binding var choice: String
    var body: some View {
        Picker("Theme", selection: $choice) {
            Text("System").tag("system"); Text("Light").tag("light"); Text("Dark").tag("dark"); Text("Black").tag("black")
        }.pickerStyle(.segmented).labelsHidden()
    }
}

enum Palettes {
    static func file(_ id: String) -> [String: Any]? {
        Bundle.main.url(forResource: id, withExtension: "json", subdirectory: "palettes").flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
    }
    static let all: [(id: String, name: String, colour: Colour)] = AppSettings.palettes.compactMap { id in
        file(id).map { (id, $0["name"] as? String ?? id, Colour(hex: $0["seed"] as? String) ?? .black) }
    }
    @MainActor private static var made: [String: Palette] = [:]
    /// The chosen colour in one mode, kept: the tiles show three at once.
    @MainActor static func look(_ settings: AppSettings, _ mode: Palette.Mode) -> Palette {
        let key = "\(settings.accent)|\(settings.customTheme)|\(mode)"
        if let known = made[key] { return known }
        let imported = settings.customTheme.isEmpty ? nil : Themes.document(settings.customTheme)
        let palette = Palette(theme: imported ?? file(settings.accent), accent: settings.accent, mode: mode, imported: imported != nil)
        if made.count > 60 { made = [:] }
        made[key] = palette
        return palette
    }
    static func name(_ id: String) -> String { all.first { $0.id == id }?.name ?? String(localized: "Your own color") }
}

struct PaletteDots: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        HStack(spacing: 0) {
            ForEach(Palettes.all, id: \.id) { palette in
                Button { withAnimation(.snappy) { settings.accent = palette.id } } label: {
                    Circle().fill(palette.colour.swiftUI).frame(width: 28, height: 28).padding(5)
                        .overlay { if settings.accent == palette.id { Circle().strokeBorder(palette.colour.swiftUI, lineWidth: 2.2) } }
                        .frame(maxWidth: .infinity, minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(.plain).accessibilityLabel(palette.name).accessibilityAddTraits(settings.accent == palette.id ? .isSelected : [])
            }
        }
        .sensoryFeedback(.selection, trigger: settings.accent)
    }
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
            .frame(height: 214).clipped().background(palette.surface.swiftUI).accessibilityHidden(true)
    }
}

struct AppearanceSettings: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        @Bindable var settings = settings
        Form {
            Section { SamplePage().listRowInsets(EdgeInsets()) }
            Section("Theme") { ThemePicker(choice: $settings.theme) }
            Section("Full screen") { ThemePicker(choice: $settings.fullscreenTheme) }
            Section("Theme color") {
                PaletteDots()
                ColorPicker("Your own color", selection: Binding { Color(uiColor: (Colour(hex: settings.accent) ?? settings.palette(.light).primary).ui) } set: { picked in
                    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
                    UIColor(picked).getRed(&r, green: &g, blue: &b, alpha: nil)
                    settings.accent = Colour(min(max(r, 0), 1), min(max(g, 0), 1), min(max(b, 0), 1)).hex
                }, supportsOpacity: false)
            }
        }
    }
}

struct ReadingSettings: View {
    @State private var settings = AppSettings.shared
    static let fonts = [("Manrope", "Manrope"), ("system", "San Francisco"), ("serif", "Noto Serif"), ("mono", "JetBrains Mono")]
    static func name(_ id: String) -> String { fonts.first { $0.0 == id }?.1 ?? id }
    private let pictures: [(String, LocalizedStringKey)] = [("original", "Original (off)"), ("invert-dark", "Invert in dark themes"), ("auto", "Auto adapt to theme"), ("monochrome", "Theme monochrome"), ("contrast", "Separate from theme")]
    var body: some View {
        @Bindable var settings = settings
        Form {
            Section { SamplePage().listRowInsets(EdgeInsets()) }
            Section("Reading") {
                Toggle("Continue from last reading position", isOn: $settings.restorePosition)
                Picker("Reading font", selection: $settings.font) { ForEach(Self.fonts, id: \.0) { Text($0.1).tag($0.0) } }
                amount("Text size", "\(Int(settings.size))", $settings.size, 12...28, 1)
                amount("Reading width", "\(Int(settings.widthPercent))%", $settings.widthPercent, 50...150, 5)
                amount("Vertical spacing", String(format: "%.2f", settings.lineHeight), $settings.lineHeight, 1.15...2.2, 0.05)
            }
            Section {
                Picker("Image appearance", selection: $settings.imageAppearance) { ForEach(pictures, id: \.0) { Text($0.1).tag($0.0) } }
                Picker("Diagram appearance", selection: $settings.svgAppearance) { ForEach(pictures, id: \.0) { Text($0.1).tag($0.0) } }
            } header: { Text("Images & diagrams") } footer: {
                Text("Auto adapts neutral ink and paper, preserving readable colors. Theme monochrome recolors the whole image. Separation preserves original colors and adds a readable backing and edge. Original files and PDF exports are unchanged.")
            }
            Section { Toggle("Show web images", isOn: $settings.webImages) } footer: {
                Text("Pictures linked from the web are downloaded when shown and cached on this device. Off, they show their description and nothing is fetched.")
            }
        }
    }
    private func amount(_ name: LocalizedStringKey, _ value: String, _ to: Binding<Double>, _ range: ClosedRange<Double>, _ step: Double) -> some View {
        VStack(alignment: .leading) {
            HStack { Text(name); Spacer(); Text(value).foregroundStyle(.secondary).monospacedDigit() }
            Slider(value: to, in: range, step: step) { Text(name) }
        }
    }
}

struct WritingSettings: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        @Bindable var settings = settings
        Form {
            Section { Toggle("Formatting buttons", isOn: $settings.formatButtons) } footer: { Text("Shown at the bottom of the note while you write in Live, Source and Split.") }
            Section { Toggle("Typewriter scrolling", isOn: $settings.typewriterScroll) } footer: { Text("Vertically centers the active line in Source, Split and Live while typing.") }
            Section { Toggle("Line numbers in Source", isOn: $settings.lineNumbers) }
            Section { Toggle("Spell check", isOn: $settings.spellCheck); Toggle("Grammar check", isOn: $settings.grammarCheck) }
            Section { Toggle("YouTube links as cards", isOn: $settings.youtubeCards) }
            Section { Toggle("LaTeX autofix on paste", isOn: $settings.latexAutofix) } footer: {
                Text("Repairs validated LaTeX errors in pasted text in Source and Live. Code, links and existing formula fragments are protected; Undo restores the paste.")
            }
        }
    }
}

struct FileSettings: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        @Bindable var settings = settings
        Form {
            Section { Toggle("Autosave existing notes", isOn: $settings.autosave) }
            Section { Picker("On startup", selection: $settings.startup) { Text("Continue where I left off").tag("restore"); Text("New note").tag("new") } } footer: {
                Text("Unsaved drafts are recovered in either mode. Welcome is shown only on first use.")
            }
        }
    }
}
