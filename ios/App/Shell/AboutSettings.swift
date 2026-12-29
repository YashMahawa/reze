import SwiftUI

/// Sizes of what Reze keeps on this device, by kind; no names of notes.
struct StorageSettings: View {
    struct Kind: Identifiable { let id: String; let name: String; let bytes: Int; let files: Int }
    @State private var kinds: [Kind] = []
    @State private var clearing = false
    var body: some View {
        ThemedForm {
            Section { usage }
            Section { ForEach(kinds.filter { !$0.id.hasPrefix("cache") }) { row($0) } } header: { Text("Kept") } footer: { Text("Notes, drafts and imported files. Reze never clears these by itself.") }
            Section {
                ForEach(kinds.filter { $0.id.hasPrefix("cache") }) { row($0) }
                Button("Clear downloaded pictures", role: .destructive) { clearing = true }.disabled(kinds.first { $0.id == "cache-web" }?.files ?? 0 == 0)
            } header: { Text("Cache") } footer: { Text("Pictures download again when a note shows them.") }
        }
        .task { await measure() }
        .confirmationDialog("Clear downloaded pictures?", isPresented: $clearing, titleVisibility: .visible) {
            Button("Clear", role: .destructive) {
                let folder = URL(filePath: WebPictures.folder)
                for file in (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] { try? FileManager.default.removeItem(at: file) }
                Task { await measure() }
            }
        }
    }
    /// All of it, and each kind's share, as iPhone Storage shows it.
    private var usage: some View {
        let total = kinds.reduce(0) { $0 + $1.bytes }, shares = [1, 0.62, 0.38, 0.2]
        return VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) { Text("Used by Reze").font(.headline); Spacer(); Text(verbatim: ByteCountFormatter.string(fromByteCount: Int64(total), countStyle: .file)).foregroundStyle(.secondary).monospacedDigit() }
            GeometryReader { room in
                HStack(spacing: 2) {
                    ForEach(Array(kinds.enumerated()), id: \.element.id) { index, kind in
                        if kind.bytes > 0 { Rectangle().fill(.tint.opacity(shares[index % 4])).frame(width: max(room.size.width * CGFloat(kind.bytes) / CGFloat(max(total, 1)) - 2, 4)) }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading).background(.primary.opacity(0.07)).clipShape(.capsule)
            }.frame(height: 14)
        }.padding(.vertical, 6).accessibilityElement(children: .combine)
    }
    private func row(_ kind: Kind) -> some View {
        LabeledContent { Text(verbatim: ByteCountFormatter.string(fromByteCount: Int64(kind.bytes), countStyle: .file)).monospacedDigit() } label: { Text(kind.name); Text("^[\(kind.files) file](inflect: true)") }
    }
    private func measure() async {
        let support = URL.applicationSupportDirectory
        let places: [(String, String, [URL])] = [
            ("notes", String(localized: "Notes in Reze's folder"), [Library.home]),
            ("drafts", String(localized: "Drafts and deleted drafts"), [support.appending(path: "drafts"), support.appending(path: "deleted-drafts")]),
            ("own", String(localized: "Imported fonts and themes"), [support.appending(path: "fonts"), support.appending(path: "themes")]),
            ("python", String(localized: "Python and its packages"), [Python.folder]),
            ("cache-web", String(localized: "Downloaded pictures"), [URL(filePath: WebPictures.folder)]),
        ]
        kinds = await Task.detached {
            places.map { id, name, folders in
                var bytes = 0, files = 0
                for folder in folders {
                    guard let walk = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey]) else { continue }
                    for case let url as URL in walk { if let known = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey]), known.isRegularFile == true { bytes += known.fileSize ?? 0; files += 1 } }
                }
                return Kind(id: id, name: name, bytes: bytes, files: files)
            }
        }.value
    }
}

struct AboutSettings: View {
    var body: some View {
        ThemedForm {
            Section {
                VStack(spacing: 6) {
                    Image("Logo").resizable().frame(width: 76, height: 76).clipShape(.rect(cornerRadius: 17)).accessibilityHidden(true)
                    Text(verbatim: "Reze").font(.title2.bold())
                    Text("Version \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")").foregroundStyle(.secondary)
                    Text(verbatim: "© Yash Mahawar · MIT License").font(.footnote).foregroundStyle(.secondary)
                }.frame(maxWidth: .infinity).padding(.vertical, 10)
            }
            UpdateSection()
            ExpirySection()
            Section {
                link("Website", "globe", "https://reze.agichaos.dev")
                link("Source code", "chevron.left.forwardslash.chevron.right", "https://github.com/YashMahawa/reze")
                link("Report a bug", "ladybug", "https://github.com/YashMahawa/reze/issues/new")
            }
        }
    }
    private func link(_ name: LocalizedStringKey, _ icon: String, _ to: String) -> some View { Link(destination: URL(string: to)!) { Glyph(name, icon) } }
}
