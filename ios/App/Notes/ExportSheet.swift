import SwiftUI

/// Export: a file made on this device, then the system's own share sheet.
struct ExportSheet: View {
    let note: NoteDocument
    @State private var settings = AppSettings.shared
    @State private var format = "pdf"
    @State private var obsidian = false
    @State private var busy = false
    @State private var made: Made?
    @State private var failed: String?
    @Environment(\.dismiss) private var dismiss
    struct Made: Identifiable { let url: URL; var id: String { url.path } }
    private static let papers = [("a3", "A3"), ("a4", "A4"), ("a5", "A5"), ("a6", "A6"), ("iso-b4", "B4 (ISO)"), ("iso-b5", "B5 (ISO)"), ("iso-b6", "B6 (ISO)"), ("letter", "Letter"), ("legal", "Legal"), ("tabloid", "Tabloid")]

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    choice("pdf", "PDF", "doc.richtext", "Vector equations, plots and real pagination.")
                    choice("md", "Markdown", "doc.text", "SVGs and diagram sources are embedded in the Markdown.")
                    choice("reze", "Portable Reze", "doc.fill", "Your Markdown and images in one editable file.")
                    choice("zip", "ZIP", "doc.zipper", "Obsidian-ready Markdown and images in one ZIP.")
                }
                if format == "pdf" {
                    Section("Page") {
                        Picker("Paper", selection: text("pageSize", "a4")) { ForEach(Self.papers, id: \.0) { Text($0.1).tag($0.0) } }
                        Picker("Document font", selection: text("fontFamily", "Manrope")) { ForEach(["Manrope", "Noto Serif", "JetBrains Mono", "Libertinus Serif", "New Computer Modern"], id: \.self) { Text($0).tag($0) } }
                        amount("Margins", "\(Int(number("margin", 14).wrappedValue)) mm", number("margin", 14), 4...40, 1)
                        amount("Font size", String(format: "%.1f pt", number("fontSize", 10.5).wrappedValue), number("fontSize", 10.5), 8...18, 0.5)
                        amount("Line spacing", String(format: "%.2f×", number("lineHeight", 1.5).wrappedValue), number("lineHeight", 1.5), 1...2.2, 0.05)
                        amount("Paragraph spacing", String(format: "%.2f em", number("paragraphSpacing", 0.65).wrappedValue), number("paragraphSpacing", 0.65), 0...2, 0.05)
                        Toggle("Page numbers", isOn: flag("pageNumbers", true))
                        Toggle("Light theme colors", isOn: flag("themed", false))
                    }
                }
            }
            .navigationTitle("Export your note").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } } }
            .safeAreaInset(edge: .bottom) {
                Button(action: export) {
                    Group { if busy { ProgressView() } else { Text("Export \(format == "md" ? "Markdown" : format == "reze" ? "Reze" : format.uppercased())") } }
                        .font(.headline).frame(maxWidth: .infinity).frame(height: 34)
                }.buttonStyle(.glassProminent).disabled(busy).padding(.horizontal, 20).padding(.bottom, 8)
            }
            .alert("Export failed", isPresented: Binding { failed != nil } set: { if !$0 { failed = nil } }) { Button("OK") {} } message: { Text(failed ?? "") }
        }
        .sheet(item: $made) { ShareSheet(url: $0.url) }
        .presentationDetents([.medium, .large])
    }

    private func choice(_ id: String, _ name: LocalizedStringKey, _ icon: String, _ words: LocalizedStringKey) -> some View {
        Button { withAnimation(.snappy) { format = id } } label: {
            HStack(spacing: 14) {
                Image(systemName: icon).font(.title3).foregroundStyle(.tint).frame(width: 28)
                VStack(alignment: .leading, spacing: 2) { Text(name).foregroundStyle(.primary); Text(words).font(.subheadline).foregroundStyle(.secondary) }
                Spacer(minLength: 8)
                if format == id { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) }
            }.contentShape(.rect)
        }.accessibilityAddTraits(format == id ? .isSelected : [])
    }
    private func number(_ key: String, _ own: Double) -> Binding<Double> { Binding { (settings.pdf[key] as? NSNumber)?.doubleValue ?? own } set: { settings.pdf[key] = $0 } }
    private func text(_ key: String, _ own: String) -> Binding<String> { Binding { settings.pdf[key] as? String ?? own } set: { settings.pdf[key] = $0 } }
    private func flag(_ key: String, _ own: Bool) -> Binding<Bool> { Binding { settings.pdf[key] as? Bool ?? own } set: { settings.pdf[key] = $0 } }
    private func amount(_ name: LocalizedStringKey, _ value: String, _ to: Binding<Double>, _ range: ClosedRange<Double>, _ step: Double) -> some View {
        VStack(alignment: .leading) {
            HStack { Text(name); Spacer(); Text(value).foregroundStyle(.secondary).monospacedDigit() }
            Slider(value: to, in: range, step: step) { Text(name) }
        }
    }

    private func export() {
        busy = true
        let note = note, format = format, accent = settings.palette(.light).primary.hex, name = note.name, markdown = note.text
        var options = settings.pdf
        options["themeAccent"] = accent
        let staged = FileManager.default.temporaryDirectory.appending(path: "export-\(UUID().uuidString)")
        let web = settings.webImages ? WebPictures.folder : ""
        Task.detached(priority: .userInitiated) {
            do {
                let assets = staged.appending(path: "assets-in"), out = staged.appending(path: "out")
                try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
                try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
                let paths = format == "md" ? [:] : note.stage(in: assets)
                let data: Data, ending: String
                switch format {
                case "pdf": (data, ending) = (try Core.call("exportPdf", ["markdown": markdown, "options": options, "assets": assets.path, "webImages": web]), "pdf")
                case "md": (data, ending) = (Data(markdown.utf8), "md")
                case "zip": (data, ending) = (try Core.call("exportObsidian", ["name": name, "markdown": markdown, "paths": paths]), "zip")
                default:
                    var held: [String: String] = [:]
                    for (target, kind) in paths { if let bytes = try? Data(contentsOf: URL(filePath: kind[1])), let url = Core.json("assetData", ["name": target], blob: bytes) as? String { held[target] = url } }
                    (data, ending) = (try Core.call("packNote", ["markdown": markdown, "assets": held, "compressed": true]), "reze")
                }
                let file = out.appending(path: "\(name).\(ending)")
                try data.write(to: file)
                try? FileManager.default.removeItem(at: assets)
                await MainActor.run { busy = false; made = Made(url: file) }
            } catch { await MainActor.run { busy = false; failed = error.localizedDescription } }
        }
    }
}

struct ShareSheet: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: [url], applicationActivities: nil) }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
