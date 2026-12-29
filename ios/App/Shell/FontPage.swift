import SwiftUI

/// Every font a note can be read in: Reze's, the phone's, ones to download, and the user's files.
struct FontPage: View {
    static let own = [("Manrope", "Manrope"), ("system", "San Francisco"), ("newyork", "New York"), ("serif", "Noto Serif"), ("rounded", "San Francisco Rounded"), ("mono", "JetBrains Mono")]
    /// The phone's families that suit long reading; the rest are one tap further.
    private static let phone = ["Avenir Next", "Baskerville", "Charter", "Georgia", "Gill Sans", "Helvetica Neue", "Hoefler Text", "Iowan Old Style", "Optima", "Palatino", "Times New Roman", "Trebuchet MS", "Verdana"].filter { UIFont.familyNames.contains($0) }

    @State private var settings = AppSettings.shared
    @State private var kept = FontLibrary.kept.map(\.file)
    @State private var coming: Set<String> = []
    @State private var importing = false
    @State private var browsing = false
    @State private var failed: String?

    private var added: [String] { let offered = Set(FontLibrary.offers.map(\.name)); return FontLibrary.families.filter { !offered.contains($0) } }
    var body: some View {
        ThemedForm {
            Section { SamplePage().listRowInsets(EdgeInsets()) }
            Section {
                Button { importing = true } label: { Glyph("Import a font file…", "square.and.arrow.down") }
                ForEach(added, id: \.self) { name in row(name, name).swipeActions { remove(name) } }
            } footer: { Text("A TTF or OTF file under 20 MB. Imported fonts are used for reading and PDF export.") }
            Section("In Reze") { ForEach(Self.own, id: \.0) { row($0.0, $0.1) } }
            Section("On this device") {
                ForEach(Self.phone + (extra.map { [$0] } ?? []), id: \.self) { row($0, $0) }
                Button { browsing = true } label: { Glyph("All fonts on this device…", "textformat") }
            }
            Section { ForEach(FontLibrary.offers) { offer($0) } } header: { Text("More to download") } footer: {
                Text("Free fonts from Google Fonts, fetched from GitHub only when you tap one and kept on this device.")
            }
        }
        .navigationTitle("Reading font").navigationBarTitleDisplayMode(.inline)
        .sensoryFeedback(.selection, trigger: settings.font)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.font]) { result in
            guard let url = try? result.get() else { return }
            do { settings.font = try FontLibrary.add(url); renew() } catch { failed = error.localizedDescription }
        }
        .sheet(isPresented: $browsing) { PhoneFonts { settings.font = $0 }.ignoresSafeArea() }
        .alert("Reze", isPresented: Binding { failed != nil } set: { if !$0 { failed = nil } }) { Button("OK") {} } message: { Text(failed ?? "") }
    }

    /// The chosen one, when it came from the full list.
    private var extra: String? {
        let id = settings.font
        return UIFont.familyNames.contains(id) && !Self.phone.contains(id) && FontLibrary.files(id) == nil ? id : nil
    }
    private func renew() { kept = FontLibrary.kept.map(\.file) }
    private func remove(_ name: String) -> some View { Button("Remove", systemImage: "trash", role: .destructive) { FontLibrary.remove(name); renew() } }
    private func row(_ id: String, _ name: String) -> some View {
        Button { settings.font = id } label: {
            HStack {
                Text(verbatim: name).font(Font(Fonts.font(id, 18))).foregroundStyle(Color.primary)
                Spacer(minLength: 8)
                if settings.font == id { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) }
            }.frame(minHeight: 30).contentShape(.rect)
        }.buttonStyle(.plain).accessibilityAddTraits(settings.font == id ? .isSelected : [])
    }
    @ViewBuilder private func offer(_ font: FontLibrary.Offer) -> some View {
        if kept.isEmpty == false, FontLibrary.files(font.name) != nil { row(font.name, font.name).swipeActions { remove(font.name) } } else {
            Button { fetch(font) } label: {
                HStack {
                    Text(verbatim: font.name).font(.system(size: 18, design: font.kind == "serif" ? .serif : .default)).foregroundStyle(Color.primary)
                    Spacer(minLength: 8)
                    Text(verbatim: Int64(font.size).formatted(.byteCount(style: .file))).font(.subheadline).foregroundStyle(.secondary)
                    ZStack { if coming.contains(font.name) { ProgressView() } else { Image(systemName: "arrow.down.circle").font(.title3).foregroundStyle(.tint) } }.frame(width: 28)
                }.frame(minHeight: 30).contentShape(.rect)
            }.buttonStyle(.plain).disabled(coming.contains(font.name)).accessibilityHint("Downloads the font")
        }
    }
    private func fetch(_ font: FontLibrary.Offer) {
        coming.insert(font.name)
        Task { @MainActor in
            do { try await FontLibrary.download(font); settings.font = font.name } catch { failed = error.localizedDescription }
            coming.remove(font.name)
            renew()
        }
    }
}

/// iOS's own list of every font on the phone.
private struct PhoneFonts: UIViewControllerRepresentable {
    let choose: (String) -> Void
    func makeCoordinator() -> Coordinator { Coordinator(choose) }
    func makeUIViewController(context: Context) -> UIFontPickerViewController {
        let picker = UIFontPickerViewController()
        picker.delegate = context.coordinator
        return picker
    }
    func updateUIViewController(_: UIFontPickerViewController, context: Context) {}
    final class Coordinator: NSObject, UIFontPickerViewControllerDelegate {
        let choose: (String) -> Void
        init(_ choose: @escaping (String) -> Void) { self.choose = choose }
        func fontPickerViewControllerDidPickFont(_ picker: UIFontPickerViewController) {
            if let family = picker.selectedFontDescriptor?.object(forKey: .family) as? String { choose(family) }
            picker.dismiss(animated: true)
        }
    }
}
