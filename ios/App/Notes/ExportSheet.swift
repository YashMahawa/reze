import PDFKit
import QuickLook
import SwiftUI

/// Export: what to make, the page being made, then the file itself with what to do next.
struct ExportSheet: View {
    let note: NoteDocument
    @State private var settings = AppSettings.shared
    @State private var format = "pdf"
    @State private var busy = false
    @State private var made: Made?
    @State private var detent = PresentationDetent.medium
    @State private var failed: String?
    @Environment(\.dismiss) private var dismiss
    struct Made: Identifiable { let url: URL; var id: String { url.path } }
    private static let papers = [("a3", "A3"), ("a4", "A4"), ("a5", "A5"), ("a6", "A6"), ("iso-b4", "B4 (ISO)"), ("iso-b5", "B5 (ISO)"), ("iso-b6", "B6 (ISO)"), ("letter", "Letter"), ("legal", "Legal"), ("tabloid", "Tabloid")]

    var body: some View {
        NavigationStack {
            ZStack {
                if let made { Finished(file: made.url).transition(.opacity.combined(with: .scale(scale: 0.94))) }
                else if busy { Making(name: note.name).transition(.opacity.combined(with: .scale(scale: 0.94))) }
                else { choices.transition(.opacity) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(settings.ground.ignoresSafeArea())
            .navigationTitle(busy || made != nil ? "" : "Export your note").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if made != nil { ToolbarItem(placement: .confirmationAction) { Button { dismiss() } label: { Image(systemName: "checkmark").foregroundStyle(settings.onTint) }.buttonStyle(.glassProminent).accessibilityLabel("Done") } }
                else { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } } }
            }
            .alert("Export failed", isPresented: Binding { failed != nil } set: { if !$0 { failed = nil } }) { Button("OK") {} } message: { Text(failed ?? "") }
        }
        .presentationDetents([.medium, .large], selection: $detent)
        .sensoryFeedback(.success, trigger: made?.id) { _, now in now != nil }
        .task { if UserDefaults.standard.string(forKey: "export") != nil { format = UserDefaults.standard.string(forKey: "export")!; if format == "hold" { busy = true } else { export() } } }
    }

    private var choices: some View {
        ThemedForm {
            Section {
                choice("pdf", "PDF", "doc.richtext", "Vector equations, plots and real pagination.")
                choice("md", "Markdown", "doc.text", "SVGs and diagram sources are embedded in the Markdown.")
                choice("reze", "Portable Reze", "doc.fill", "Your Markdown and images in one editable file.")
                choice("zip", "ZIP", "doc.zipper", "Obsidian-ready Markdown and images in one ZIP.")
            }
            if format == "pdf" {
                Section("Page") {
                    Choice("Paper", "doc", text("pageSize", "a4"), Self.papers)
                    Choice("Document font", "textformat", text("fontFamily", "Manrope"), (["Manrope", "Noto Serif", "JetBrains Mono", "Libertinus Serif", "New Computer Modern"] + FontLibrary.families).map { ($0, $0) })
                    Toggle(isOn: flag("pageNumbers", true)) { Glyph("Page numbers", "number") }
                    Toggle(isOn: flag("themed", false)) { Glyph("Light theme colors", "paintpalette") }
                }
                Section("Spacing") {
                    amount("Margins", "\(Int(number("margin", 14).wrappedValue)) mm", "rectangle.portrait", "rectangle.portrait.inset.filled", number("margin", 14), 4...40, 1)
                    amount("Font size", String(format: "%.1f pt", number("fontSize", 10.5).wrappedValue), "textformat.size.smaller", "textformat.size.larger", number("fontSize", 10.5), 8...18, 0.5)
                    amount("Line spacing", String(format: "%.2f×", number("lineHeight", 1.5).wrappedValue), "arrow.down.and.line.horizontal.and.arrow.up", "arrow.up.and.line.horizontal.and.arrow.down", number("lineHeight", 1.5), 1...2.2, 0.05)
                    amount("Paragraph spacing", String(format: "%.2f em", number("paragraphSpacing", 0.65).wrappedValue), "text.justify", "text.append", number("paragraphSpacing", 0.65), 0...2, 0.05)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            Button(action: export) {
                Text("Export \(format == "md" ? "Markdown" : format == "reze" ? "Reze" : format.uppercased())")
                    .font(.headline).foregroundStyle(settings.onTint).frame(maxWidth: .infinity).frame(height: 34)
            }.buttonStyle(.glassProminent).padding(.horizontal, 20).padding(.bottom, 8)
        }
    }

    private func choice(_ id: String, _ name: LocalizedStringKey, _ icon: String, _ words: LocalizedStringKey) -> some View {
        Button { withAnimation(.snappy) { format = id } } label: {
            HStack(spacing: 14) {
                Image(systemName: icon).font(.system(size: 18, weight: .medium)).foregroundStyle(format == id ? AnyShapeStyle(settings.onTint) : AnyShapeStyle(.tint)).frame(width: 40, height: 40)
                    .background(format == id ? AnyShapeStyle(.tint) : AnyShapeStyle(.tint.opacity(0.14)), in: .rect(cornerRadius: 11, style: .continuous))
                VStack(alignment: .leading, spacing: 2) { Text(name).font(.body.weight(.medium)).foregroundStyle(.primary); Text(words).font(.footnote).foregroundStyle(.secondary) }
                Spacer(minLength: 8)
                Image(systemName: format == id ? "checkmark.circle.fill" : "circle").font(.title3).foregroundStyle(format == id ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary)).contentTransition(.symbolEffect(.replace))
            }.contentShape(.rect)
        }.buttonStyle(.plain).sensoryFeedback(.selection, trigger: format).accessibilityAddTraits(format == id ? .isSelected : [])
    }
    private func number(_ key: String, _ own: Double) -> Binding<Double> { Binding { (settings.pdf[key] as? NSNumber)?.doubleValue ?? own } set: { settings.pdf[key] = $0 } }
    private func text(_ key: String, _ own: String) -> Binding<String> { Binding { settings.pdf[key] as? String ?? own } set: { settings.pdf[key] = $0 } }
    private func flag(_ key: String, _ own: Bool) -> Binding<Bool> { Binding { settings.pdf[key] as? Bool ?? own } set: { settings.pdf[key] = $0 } }
    private func amount(_ name: LocalizedStringKey, _ value: String, _ small: String, _ large: String, _ to: Binding<Double>, _ range: ClosedRange<Double>, _ step: Double) -> some View {
        Amount(name: name, value: value, small: Image(systemName: small), large: Image(systemName: large), to: to, range: range, step: step)
    }

    private func export() {
        withAnimation(.smooth) { busy = true; detent = .medium }
        let work = Exporter.Work(note, markdown: note.text, format: format)
        Task.detached(priority: .userInitiated) {
            do { let file = try work.run(); await MainActor.run { withAnimation(.smooth(duration: 0.45)) { busy = false; made = Made(url: file) } } } catch { await MainActor.run { withAnimation(.smooth) { busy = false }; failed = error.localizedDescription } }
        }
    }
}

/// A page writing itself while the file is made, sheet after sheet.
private struct Making: View {
    let name: String
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var began = Date.now
    private static let lines: [CGFloat] = [0.55, 1, 0.94, 0.98, 0.62, 0, 1, 0.9, 0.4]
    private static let turn = 1.9

    var body: some View {
        VStack(spacing: 28) {
            if still || !settings.motion { sheet(1).frame(width: 128, height: 168) } else {
                TimelineView(.animation) { clock in
                    let time = clock.date.timeIntervalSince(began) / Self.turn, at = time - floor(time)
                    ZStack {
                        sheet(1).rotationEffect(.degrees(5)).offset(x: 12, y: 4).opacity(0.55)
                        sheet(1).rotationEffect(.degrees(-4)).offset(x: -10, y: 2).opacity(0.75)
                        // The written sheet leaves upwards as the next begins.
                        let gone = ease(max(0, (at - 0.82) / 0.18))
                        sheet(0)
                        sheet(min(1, at / 0.78)).offset(y: -gone * 70).rotationEffect(.degrees(gone * -7)).opacity(1 - gone)
                    }.frame(width: 128, height: 168)
                }
            }
            VStack(spacing: 5) {
                Text("Preparing your note").font(.headline)
                Text(name).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(30).accessibilityElement(children: .combine).accessibilityAddTraits(.updatesFrequently)
    }
    private func ease(_ x: Double) -> Double { x * x * (3 - 2 * x) }
    private func sheet(_ written: Double) -> some View {
        let look = settings.palette(.light), count = Double(Self.lines.count)
        return VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(Self.lines.enumerated()), id: \.offset) { index, length in
                let share = min(max(written * count - Double(index), 0), 1)
                if length == 0 { RoundedRectangle(cornerRadius: 5).fill(look.primary.swiftUI.opacity(0.2 * share)).frame(height: 24) } else {
                    Capsule().fill((index == 0 ? look.heading ?? look.primary : look.text).swiftUI.opacity(index == 0 ? 1 : 0.3)).frame(width: 92 * length * ease(share), height: index == 0 ? 7 : 4)
                }
            }
        }
        .padding(18).frame(width: 128, height: 168, alignment: .topLeading)
        .background(look.surface.swiftUI, in: .rect(cornerRadius: 12, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.black.opacity(0.08), lineWidth: 0.7) }
        .shadow(color: .black.opacity(scheme == .dark ? 0.4 : 0.12), radius: 10, y: 5)
    }
}

/// The file, as it looks, and where it can go.
private struct Finished: View {
    let file: URL
    @State private var settings = AppSettings.shared
    @State private var picture: UIImage?
    @State private var pages = 0
    @State private var shown: URL?
    @State private var sharing = false
    @State private var keeping = false
    @State private var arrived = false

    var body: some View {
        VStack(spacing: 16) {
            Button { shown = file } label: {
                Group {
                    if let picture { Image(uiImage: picture).resizable().scaledToFit().clipShape(.rect(cornerRadius: 8, style: .continuous)).shadow(color: .black.opacity(0.18), radius: 12, y: 6) }
                    else { Image(systemName: file.pathExtension == "zip" ? "doc.zipper" : file.pathExtension == "md" ? "doc.text.fill" : "doc.fill").font(.system(size: 84, weight: .light)).foregroundStyle(.tint) }
                }
                .overlay(alignment: .bottomTrailing) {
                    Image(systemName: "checkmark.circle.fill").font(.system(size: 30, weight: .semibold)).symbolRenderingMode(.palette).foregroundStyle(settings.onTint, .tint)
                        .symbolEffect(.bounce, value: arrived).offset(x: 11, y: 11)
                }
            }
            .buttonStyle(TileStyle()).accessibilityLabel("Open").frame(maxHeight: .infinity)
            VStack(spacing: 3) {
                Text(file.lastPathComponent).font(.headline).lineLimit(1).truncationMode(.middle)
                Text(details).font(.subheadline).foregroundStyle(.secondary).monospacedDigit()
            }
            Button { sharing = true } label: { Label("Share", systemImage: "square.and.arrow.up").font(.headline).foregroundStyle(settings.onTint).frame(maxWidth: .infinity).frame(height: 34) }.buttonStyle(.glassProminent)
            HStack(spacing: 12) {
                Button { shown = file } label: { Label("Open", systemImage: "eye").frame(maxWidth: .infinity).frame(height: 30) }
                Button { keeping = true } label: { Label("Save to Files", systemImage: "folder").frame(maxWidth: .infinity).frame(height: 30) }
            }.buttonStyle(.glass).font(.subheadline.weight(.medium))
        }
        .padding(.horizontal, 24).padding(.bottom, 12).frame(maxWidth: 520)
        .quickLookPreview($shown)
        .sheet(isPresented: $sharing) { ShareSheet(url: file).presentationDetents([.medium, .large]) }
        .sheet(isPresented: $keeping) { KeepFile(url: file).ignoresSafeArea() }
        .task {
            if file.pathExtension == "pdf" {
                (picture, pages) = await Task.detached { [file] in
                    guard let document = PDFDocument(url: file), let first = document.page(at: 0) else { return (nil, 0) }
                    return (first.thumbnail(of: CGSize(width: 900, height: 900), for: .cropBox), document.pageCount)
                }.value
            }
            arrived = true
        }
        .accessibilityAction(.magicTap) { sharing = true }
    }
    private var details: String {
        let size = ByteCountFormatter.string(fromByteCount: Int64((try? file.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0), countStyle: .file)
        return (pages > 0 ? [String(AttributedString(localized: "^[\(pages) page](inflect: true)").characters), size] : [size]).joined(separator: " · ")
    }
}

/// Files' own picker, to keep a copy anywhere.
private struct KeepFile: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIDocumentPickerViewController { UIDocumentPickerViewController(forExporting: [url], asCopy: true) }
    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}
}

struct ShareSheet: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: [url], applicationActivities: nil) }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
