import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

extension Themes {
    struct Saved: Codable, Identifiable, Equatable { let id: String; var name: String }
    static let presets: [(id: String, name: String)] = {
        guard let url = Bundle.main.url(forResource: "index", withExtension: "json", subdirectory: "themes"), let list = (try? Data(contentsOf: url)).flatMap({ try? JSONSerialization.jsonObject(with: $0) as? [[String: Any]] }) else { return [] }
        return list.compactMap { item in (item["id"] as? String).map { ("preset:" + $0, item["name"] as? String ?? $0) } }
    }()
    static func preset(_ id: String) -> [String: Any]? {
        let name = String(id.dropFirst(7))
        return Bundle.main.url(forResource: "\(name).reze-theme", withExtension: "json", subdirectory: "themes").flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
    }
    static func add(_ url: URL) throws -> Saved {
        let reached = url.startAccessingSecurityScopedResource()
        defer { if reached { url.stopAccessingSecurityScopedResource() } }
        let copy = URL.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.copyItem(at: url, to: copy)
        defer { try? FileManager.default.removeItem(at: copy) }
        let reply = Core.json("themeLibrary", ["request": ["op": "install", "root": folder, "source": copy.path, "fileName": url.lastPathComponent]]) as? [String: Any]
        guard let id = reply?["id"] as? String else { throw Core.Failure(message: String(localized: "Theme not applied; previous appearance kept.") + " " + (reply?["error"] as? String ?? "")) }
        return Saved(id: id, name: reply?["name"] as? String ?? url.deletingPathExtension().lastPathComponent)
    }
    /// The theme in use as a file: JSON, or a ZIP with its pictures.
    static func export(_ theme: [String: Any]) -> URL? {
        let place = URL.temporaryDirectory.appending(path: "theme-export")
        guard let reply = Core.json("themeLibrary", ["request": ["op": "export", "root": folder, "theme": theme, "destination": place.path]]) as? [String: Any], let ending = reply["extension"] as? String else { return nil }
        let name = (theme["name"] as? String ?? "theme").replacingOccurrences(of: "/", with: "-")
        let out = URL.temporaryDirectory.appending(path: "\(name).\(ending.trimmingCharacters(in: CharacterSet(charactersIn: ".")))")
        try? FileManager.default.removeItem(at: out)
        try? FileManager.default.moveItem(at: place, to: out)
        return FileManager.default.fileExists(atPath: out.path) ? out : nil
    }
    @MainActor private static var player: AVAudioPlayer?
    /// The cats say hello, unless the phone is on silent.
    @MainActor static func meow() {
        guard let url = Bundle.main.url(forResource: "meow", withExtension: "wav") else { return }
        try? AVAudioSession.sharedInstance().setCategory(.ambient, options: .mixWithOthers)
        player = try? AVAudioPlayer(contentsOf: url)
        player?.play()
    }
}

/// Settings › Appearance › Custom theme.
struct ThemeSettings: View {
    @State private var settings = AppSettings.shared
    @State private var importing = false
    @State private var failed: String?
    @State private var shared: ExportSheet.Made?
    @State private var renaming: Themes.Saved?
    @State private var name = ""
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        @Bindable var settings = settings
        let theme = settings.themeDocument
        ThemedForm {
            Section { SamplePage().listRowInsets(EdgeInsets()) }
            Section {
                row("", String(localized: "Built-in"))
                ForEach(Themes.presets, id: \.id) { row($0.id, $0.name) }
                ForEach(settings.savedThemes) { saved in
                    row(saved.id, saved.name)
                        .swipeActions { Button("Remove", systemImage: "trash", role: .destructive) { remove(saved) }; Button("Rename", systemImage: "pencil") { name = saved.name; renaming = saved } }
                        .contextMenu { Button("Rename", systemImage: "pencil") { name = saved.name; renaming = saved }; Button("Remove", systemImage: "trash", role: .destructive) { remove(saved) } }
                }
            } footer: { Text("Choose a bundled preset or import your own theme (JSON, or a ZIP with pictures) to customize controls, colors, reading typography and backgrounds. Reading font and text size remain yours.") }
            Section {
                Button { importing = true } label: { Glyph("Import theme…", "square.and.arrow.down") }
                if let theme { Button { if let url = Themes.export(theme) { shared = .init(url: url) } } label: { Glyph("Export theme…", "square.and.arrow.up") } }
                NavigationLink { GuidePage() } label: { Glyph("Theme authoring guide", "book") }
            }
            if let theme {
                let pattern = Backdrop.pattern(theme, settings.mode(dark: scheme == .dark), settings)
                Section {
                    Picker("Pattern", selection: Binding { pattern.kind } set: { settings.patternKind = $0 }) {
                        Text("None").tag("none"); Text("Cat paws").tag("paws"); Text("Dots").tag("dots"); Text("Grid").tag("grid"); Text("Diagonal").tag("diagonal"); Text("Gradient").tag("gradient")
                    }
                    if pattern.kind != "none" {
                        amount("Visibility", "\(Int((pattern.opacity * 100).rounded()))%", pattern.opacity, 0...0.25, 0.01) { settings.patternOpacity = $0 }
                        if pattern.kind == "paws" { amount("Paw size", "\(Int(pattern.size)) px", pattern.size, 8...64, 1) { settings.patternSize = $0 } }
                        if pattern.kind != "gradient" { amount("Pattern spacing", "\(Int(pattern.spacing)) px", pattern.spacing, 12...192, 1) { settings.patternSpacing = $0 } }
                    }
                    Button("Use theme background") { settings.clearPattern() }
                } header: { Text("Reading background") } footer: { Text("Viewing only. Your theme file, notes and PDF exports are unchanged.") }
            }
        }
        .navigationTitle("Custom theme").navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json, .zip]) { result in
            guard let url = try? result.get() else { return }
            do { let saved = try Themes.add(url); settings.savedThemes.append(saved); use(saved.id) } catch { failed = error.localizedDescription }
        }
        .alert("Reze", isPresented: Binding { failed != nil } set: { if !$0 { failed = nil } }) { Button("OK") {} } message: { Text(failed ?? "") }
        .alert("Rename", isPresented: Binding { renaming != nil } set: { if !$0 { renaming = nil } }) {
            TextField("Theme name", text: $name).autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Rename") { if let at = settings.savedThemes.firstIndex(where: { $0.id == renaming?.id }), !name.isEmpty { settings.savedThemes[at].name = String(name.prefix(80)) } }
        }
        .sheet(item: $shared) { ShareSheet(url: $0.url) }
    }
    private func use(_ id: String) {
        if id == "preset:lazy-sunday-cats", settings.customTheme != id { Themes.meow() }
        settings.clearPattern()
        withAnimation(.snappy) { settings.customTheme = id }
    }
    private func remove(_ saved: Themes.Saved) {
        if settings.customTheme == saved.id { use("") }
        settings.savedThemes.removeAll { $0.id == saved.id }
        for place in ["\(saved.id).json", saved.id] { try? FileManager.default.removeItem(at: URL(filePath: Themes.folder).appending(path: place)) }
    }
    private func row(_ id: String, _ name: String) -> some View {
        Button { use(id) } label: {
            HStack(spacing: 14) {
                MiniPage(look: Palette(theme: id.isEmpty ? Palettes.file(settings.accent) : Themes.document(id), accent: settings.accent, mode: settings.mode(dark: scheme == .dark), imported: !id.isEmpty))
                    .frame(width: 38, height: 48).clipShape(.rect(cornerRadius: 8, style: .continuous)).overlay { RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(.primary.opacity(0.14), lineWidth: 0.7) }
                Text(name).foregroundStyle(.primary); Spacer(); if settings.customTheme == id { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) } }.contentShape(.rect)
        }.buttonStyle(.plain).accessibilityAddTraits(settings.customTheme == id ? .isSelected : [])
    }
    private func amount(_ name: LocalizedStringKey, _ words: String, _ value: Double, _ range: ClosedRange<Double>, _ step: Double, _ set: @escaping (Double) -> Void) -> some View {
        Amount(name: name, value: words, small: Image(systemName: "minus"), large: Image(systemName: "plus"), to: Binding { value } set: { set($0) }, range: range, step: step)
    }
}

/// The guide to making themes, read in Reze's own reader.
struct GuidePage: View {
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        let palette = settings.palette(settings.mode(dark: scheme == .dark))
        let text = Bundle.main.url(forResource: "THEMING", withExtension: "md").flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
        GeometryReader { room in
            ReadPageView(text: text, style: .make(settings, palette), widthPercent: settings.widthPercent, insets: UIEdgeInsets(top: room.safeAreaInsets.top, left: 0, bottom: room.safeAreaInsets.bottom, right: 0)) { page in
                page.onLink = { if let url = URL(string: $0), url.scheme != nil { UIApplication.shared.open(url) } }
            }.ignoresSafeArea()
        }
        .background(palette.surface.swiftUI.ignoresSafeArea())
        .navigationTitle("Theme authoring guide").navigationBarTitleDisplayMode(.inline)
    }
}
