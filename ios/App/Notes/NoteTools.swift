import SwiftUI
import PhotosUI
import UniformTypeIdentifiers

/// Formula repairs found in the note, to choose from before any is made.
struct RepairReview: View {
    struct Repair: Identifiable { let id: Int; let reason: String, before: String, after: String }
    let repairs: [Repair], more: Bool
    let apply: ([Int]) -> Void
    @State private var chosen: Set<Int>
    @Environment(\.dismiss) private var dismiss

    init(_ repairs: [Repair], more: Bool, apply: @escaping ([Int]) -> Void) {
        (self.repairs, self.more, self.apply) = (repairs, more, apply)
        _chosen = State(initialValue: Set(repairs.map(\.id)))
    }
    /// The repairs the shared core suggests, and whether there are more after them.
    static func find(in text: String) -> ([Repair], Bool)? {
        guard let reply = Core.json("agent", ["request": ["action": "latex_review"], "content": text]) as? [String: Any], let result = reply["result"] as? [String: Any], let items = result["repairs"] as? [[String: Any]] else { return nil }
        return (items.compactMap { item in (item["index"] as? Int).map { Repair(id: $0, reason: item["reason"] as? String ?? "", before: item["before"] as? String ?? "", after: item["after"] as? String ?? "") } }, result["truncated"] as? Bool ?? false)
    }
    static func apply(_ indices: [Int], to text: String) -> String? {
        ((Core.json("agent", ["request": ["action": "latex_apply", "repairIndices": indices], "content": text]) as? [String: Any])?["result"] as? [String: Any])?["patchedContent"] as? String
    }
    var body: some View {
        NavigationStack {
            ThemedList {
                ForEach(repairs) { repair in
                    Button { chosen.formSymmetricDifference([repair.id]) } label: {
                        HStack(alignment: .top, spacing: 14) {
                            Image(systemName: chosen.contains(repair.id) ? "checkmark.circle.fill" : "circle").font(.title3).foregroundStyle(chosen.contains(repair.id) ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            VStack(alignment: .leading, spacing: 4) {
                                Text(repair.reason).font(.subheadline.weight(.semibold)).foregroundStyle(.primary)
                                Text(repair.before).font(.custom("JetBrains Mono", size: 13)).strikethrough(color: .secondary).foregroundStyle(.secondary)
                                Text(repair.after).font(.custom("JetBrains Mono", size: 13)).foregroundStyle(.tint)
                            }
                        }
                        .contentShape(.rect)
                    }.buttonStyle(.plain).accessibilityAddTraits(chosen.contains(repair.id) ? .isSelected : [])
                }
                if more { Text("More repairs are available. Review again after applying these.").font(.footnote).foregroundStyle(.secondary) }
            }
            .navigationTitle("Review formula repairs").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Apply selected", systemImage: "checkmark") { dismiss(); apply(chosen.sorted()) }.disabled(chosen.isEmpty) }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

/// Everything the "…" menu opens over a note.
struct NoteSheets: ViewModifier {
    @Environment(Router.self) private var router
    let note: NoteDocument, writer: Writer
    @Binding var tool: Tool?
    let edit: (String) -> Void
    let say: (String) -> Void
    enum Tool: Equatable { case statistics, repairs, picture, files, saveAs, share }
    @State private var photos: [PhotosPickerItem] = []
    @State private var repairs: Repairs?
    @State private var shared: Made?
    struct Repairs: Identifiable { let id = UUID(); let list: [RepairReview.Repair]; let more: Bool; let text: String }
    struct Made: Identifiable { let url: URL; var id: String { url.path } }

    private func on(_ which: Tool) -> Binding<Bool> { Binding { tool == which } set: { if !$0, tool == which { tool = nil } } }

    func body(content: Content) -> some View {
        content
            .alert("Word count and reading time", isPresented: on(.statistics)) { Button("Close") {} } message: { Text(counts) }
            .photosPicker(isPresented: on(.picture), selection: $photos, matching: .images)
            .onChange(of: photos) { _, picked in if !picked.isEmpty { photos = []; take(picked) } }
            .fileImporter(isPresented: on(.files), allowedContentTypes: [.image, .svg], allowsMultipleSelection: true) { result in
                guard let urls = try? result.get() else { return }
                insert(urls.compactMap { url in
                    let reached = url.startAccessingSecurityScopedResource()
                    defer { if reached { url.stopAccessingSecurityScopedResource() } }
                    return (try? Data(contentsOf: url)).flatMap { picture($0, url.deletingPathExtension().lastPathComponent, url.pathExtension.lowercased()) }
                }.joined(separator: "\n\n"))
            }
            .fileExporter(isPresented: on(.saveAs), document: tool == .saveAs ? PackedNote(note) : nil, contentType: note.portable ? UTType.rezeNote : UTType.markdown, defaultFilename: note.name) { result in
                if case .success(let url) = result { Library.shared.refresh(); router.open(Library.shared.openNote(url)) } else if case .failure(let error) = result { Library.shared.message = error.localizedDescription }
            }
            .sheet(item: $repairs) { found in
                RepairReview(found.list, more: found.more) { indices in
                    guard note.text == found.text else { return say(String(localized: "The note changed. Review its formulas again.")) }
                    guard let next = RepairReview.apply(indices, to: found.text) else { return }
                    edit(next)
                    say(String(localized: "Fixed \(indices.count) formulas"))
                }
            }
            .sheet(item: $shared) { ShareSheet(url: $0.url) }
            .onChange(of: tool) { _, now in
                switch now {
                case .repairs:
                    tool = nil
                    guard let (list, more) = RepairReview.find(in: note.text), !list.isEmpty else { return say(String(localized: "No formula problems found")) }
                    repairs = Repairs(list: list, more: more, text: note.text)
                case .share:
                    tool = nil
                    note.save()
                    let place = URL.temporaryDirectory.appending(path: note.url.lastPathComponent)
                    do { try note.packed().write(to: place, options: .atomic); shared = Made(url: place) } catch { Library.shared.message = error.localizedDescription }
                default: break
                }
            }
            .onReceive(NotificationCenter.default.publisher(for: .dropped)) { drop in
                guard drop.userInfo?["router"] as? Router === router, router.current === note, let pictures = drop.object as? [Drops.Picture] else { return }
                insert(pictures.compactMap { picture($0.data, $0.name, $0.ending) }.joined(separator: "\n\n"))
            }
            .onChange(of: writer.wantsPicture) { _, wants in if wants { writer.wantsPicture = false; tool = .picture } }
    }
    private var counts: String {
        guard tool == .statistics, let found = Core.json("counts", ["markdown": note.text]) as? [Int], found.count == 2 else { return "" }
        return String(localized: "\(found[0]) words\n\(found[1]) characters\n\((found[0] + 199) / 200) min reading time")
    }
    private func picture(_ data: Data, _ name: String, _ ending: String) -> String? {
        note.add(picture: data, named: name, ending: ending).map { "![\(name.replacingOccurrences(of: "[", with: "\\[").replacingOccurrences(of: "]", with: "\\]"))](<\($0)>)" }
    }
    private func take(_ picked: [PhotosPickerItem]) {
        Task { @MainActor in
            var out: [String] = []
            for item in picked {
                guard let data = try? await item.loadTransferable(type: Data.self) else { continue }
                let made = Drops.shared(data, item.supportedContentTypes.compactMap(\.preferredFilenameExtension).first?.lowercased() ?? "jpg", "image")
                if let text = picture(made.data, made.name, made.ending) { out.append(text) }
            }
            insert(out.joined(separator: "\n\n"))
        }
    }
    /// At the caret, or after the note while it is read.
    private func insert(_ markdown: String) {
        guard !markdown.isEmpty else { return }
        if note.mode != "reader", let view = writer.view { writer.replace(view.selectedRange, markdown) }
        else { edit(note.text.trimmingCharacters(in: .whitespacesAndNewlines) + "\n\n" + markdown + "\n") }
    }
}

struct PackedNote: FileDocument {
    static let readableContentTypes: [UTType] = [UTType.markdown, UTType.rezeNote]
    let data: Data
    init(_ note: NoteDocument) { data = (try? note.packed()) ?? Data() }
    init(configuration: ReadConfiguration) throws { data = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}
