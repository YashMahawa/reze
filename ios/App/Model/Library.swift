import SwiftUI
import UniformTypeIdentifiers

extension UTType {
    static let rezeNote = UTType("dev.agichaos.reze.note") ?? .data
    static let markdown = UTType("net.daringfireball.markdown") ?? .plainText
}

/// A note or folder in the open folder.
struct Entry: Identifiable, Hashable {
    let url: URL
    let folder: Bool
    var changed: Date?
    var id: String { url.path }
    var name: String { url.lastPathComponent }
}

/// A note opened before.
struct RecentNote: Codable, Identifiable, Equatable {
    var bookmark: Data
    var path: String
    var opened: Date
    var pinned = false
    /// Where it was read to (UTF-16), and in which mode.
    var place = 0
    var mode = "reader"
    var id: String { path }
    var name: String { (path as NSString).lastPathComponent }
    var folder: String { ((path as NSString).deletingLastPathComponent as NSString).lastPathComponent }
}

/// Folders, notes and recents. Notes are plain files the user owns: Reze keeps
/// only a bookmark to them.
@Observable
final class Library {
    static let shared = Library()
    static let extensions: Set<String> = ["md", "markdown", "mdown", "reze", "smd", "fmd", "txt"]

    /// The open folder: the user's own, or Reze's in Files.
    private(set) var root: URL
    private(set) var recents: [RecentNote] = []
    private(set) var children: [String: [Entry]] = [:]
    var expanded: Set<String> = []
    /// Notes open now, the one read last first.
    private(set) var open: [NoteDocument] = []
    var message: String?

    @ObservationIgnored private var access: URL?
    static let home = URL.documentsDirectory
    private static let recentFile = URL.applicationSupportDirectory.appending(path: "recent.json")

    private init() {
        root = Self.home
        try? FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
        if let mark = UserDefaults.standard.data(forKey: "folder"), let url = Self.resolve(mark), url.startAccessingSecurityScopedResource() || FileManager.default.isReadableFile(atPath: url.path) {
            root = url
            access = url
        }
        if let data = try? Data(contentsOf: Self.recentFile), let list = try? JSONDecoder().decode([RecentNote].self, from: data) {
            // An update moves Reze's own folder: the same note must not count as another.
            var seen = Set<String>()
            recents = list.map { var note = $0; note.path = Self.here(note.path); return note }.filter { seen.insert($0.path).inserted }
        }
        if !UserDefaults.standard.bool(forKey: "welcomed") { welcome() }
        refresh()
    }

    var isHome: Bool { root == Self.home }
    var title: String { isHome ? String(localized: "Notes") : root.lastPathComponent }

    /// The first start's note, with its pictures, in Reze's own folder.
    private func welcome() {
        UserDefaults.standard.set(true, forKey: "welcomed")
        guard let folder = Bundle.main.url(forResource: "welcome", withExtension: nil), let text = try? String(contentsOf: folder.appending(path: "Welcome.md"), encoding: .utf8) else { return }
        var assets: [String: String] = [:]
        for file in (try? FileManager.default.contentsOfDirectory(at: folder.appending(path: "assets"), includingPropertiesForKeys: nil)) ?? [] {
            let name = "assets/\(file.lastPathComponent)"
            if let data = try? Data(contentsOf: file), let url = Core.json("assetData", ["name": name], blob: data) as? String { assets[name] = url }
        }
        if let data = try? Core.call("packNote", ["markdown": text, "assets": assets, "compressed": true]) { try? data.write(to: Self.home.appending(path: "Welcome.reze")) }
    }

    // MARK: Folder

    /// A path in Reze's own folder, where that folder is now.
    static func here(_ path: String) -> String {
        guard let old = path.firstMatch(of: /^.*\/Containers\/Data\/Application\/[0-9A-F-]{36}\/Documents(?=\/|$)/) else { return path }
        return home.path(percentEncoded: false).replacing(/\/$/, with: "") + path[old.range.upperBound...]
    }

    static func resolve(_ mark: Data) -> URL? {
        var stale = false
        return try? URL(resolvingBookmarkData: mark, bookmarkDataIsStale: &stale)
    }

    func openFolder(_ url: URL) {
        let reached = url.startAccessingSecurityScopedResource()
        guard let mark = try? url.bookmarkData() else { message = String(localized: "This folder could not be opened"); if reached { url.stopAccessingSecurityScopedResource() }; return }
        access?.stopAccessingSecurityScopedResource()
        access = url
        root = url
        expanded = []
        UserDefaults.standard.set(mark, forKey: "folder")
        refresh()
    }
    func closeFolder() {
        access?.stopAccessingSecurityScopedResource()
        access = nil
        root = Self.home
        expanded = []
        UserDefaults.standard.removeObject(forKey: "folder")
        refresh()
    }

    func refresh() {
        let folders = [root] + expanded.map { URL(filePath: $0) }
        let read = folders.map { ($0.path, Self.list($0)) }
        children = Dictionary(read) { a, _ in a }
    }

    private static func list(_ folder: URL) -> [Entry] {
        let found = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey], options: .skipsHiddenFiles)) ?? []
        return found.compactMap { url in
            let directory = (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory ?? false
            guard directory || extensions.contains(url.pathExtension.lowercased()) else { return nil }
            return Entry(url: url, folder: directory, changed: directory ? nil : (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate)
        }.sorted { a, b in a.folder != b.folder ? a.folder : a.name.localizedStandardCompare(b.name) == .orderedAscending }
    }

    func toggle(_ entry: Entry) {
        if expanded.remove(entry.id) == nil { expanded.insert(entry.id); children[entry.id] = Self.list(entry.url) }
    }
    /// The rows the tree shows, with their depth.
    var rows: [(entry: Entry, depth: Int)] {
        func below(_ path: String, _ depth: Int) -> [(Entry, Int)] {
            (children[path] ?? []).flatMap { entry in [(entry, depth)] + (entry.folder && expanded.contains(entry.id) ? below(entry.id, depth + 1) : []) }
        }
        return below(root.path, 0).map { (entry: $0.0, depth: $0.1) }
    }

    /// Every note under the open folder, for links and search. Off the main thread.
    static func notes(under root: URL) -> [URL] {
        let walk = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles, .skipsPackageDescendants])
        var out: [URL] = []
        while let url = walk?.nextObject() as? URL, out.count < 20_000 { if extensions.contains(url.pathExtension.lowercased()) { out.append(url) } }
        return out
    }

    // MARK: Making and changing

    static func free(_ name: String, _ ending: String, in folder: URL) -> URL {
        let suffix = ending.isEmpty ? "" : ".\(ending)"
        var url = folder.appending(path: name + suffix), n = 2
        while FileManager.default.fileExists(atPath: url.path) { url = folder.appending(path: "\(name) \(n)\(suffix)"); n += 1 }
        return url
    }

    /// Where a new note goes when no folder is open: the chosen folder, or Reze's own.
    private(set) var place: URL? = {
        guard let url = UserDefaults.standard.data(forKey: "newNoteFolder").flatMap(resolve) else { return nil }
        _ = url.startAccessingSecurityScopedResource()
        return url
    }()
    func setPlace(_ url: URL?) {
        place?.stopAccessingSecurityScopedResource()
        guard let url else { place = nil; UserDefaults.standard.removeObject(forKey: "newNoteFolder"); return }
        _ = url.startAccessingSecurityScopedResource()
        guard let mark = try? url.bookmarkData() else { message = String(localized: "This folder could not be opened"); return }
        place = url
        UserDefaults.standard.set(mark, forKey: "newNoteFolder")
    }
    /// A note's text, open or not.
    func words(of url: URL) -> String? {
        if let here = open.first(where: { $0.url.standardizedFileURL == url.standardizedFileURL }) { return here.text }
        guard let data = try? Data(contentsOf: url) else { return nil }
        return (Core.json("openNote", ["extension": url.pathExtension], blob: data) as? [String: Any])?["markdown"] as? String
    }
    func newNote(portable: Bool, in folder: URL? = nil) -> NoteDocument? {
        let url = Self.free(String(localized: "Untitled"), portable ? "reze" : "md", in: folder ?? (isHome ? place ?? root : root))
        do {
            try (portable ? Core.call("packNote", ["markdown": "", "assets": [String: String](), "compressed": true]) : Data()).write(to: url, options: .withoutOverwriting)
            refresh()
            let note = openNote(url)
            note?.mode = "live"
            return note
        } catch { message = error.localizedDescription; return nil }
    }
    /// A note made from a `[[link]]` that named none.
    func createNote(named name: String) {
        let url = root.appending(path: name.replacingOccurrences(of: "/", with: "-") + ".md")
        do { try Data().write(to: url, options: .withoutOverwriting); refresh() } catch { message = error.localizedDescription }
    }
    /// Notes closed lately, the last first.
    private(set) var closed: [URL] = []
    func reopen() -> NoteDocument? {
        while let url = closed.first { closed.removeFirst(); if FileManager.default.fileExists(atPath: url.path) { return openNote(url) } }
        return nil
    }
    func newFolder(_ name: String, in folder: URL? = nil) {
        do { try FileManager.default.createDirectory(at: Self.free(name, "", in: folder ?? root), withIntermediateDirectories: false); refresh() } catch { message = error.localizedDescription }
    }

    /// Renames a note or folder, and points the open folder's links at its new name.
    func rename(_ url: URL, to name: String) {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "/", with: "-")
        let directory = (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory ?? false
        guard !clean.isEmpty, !clean.hasPrefix(".") else { return }
        let ending = url.pathExtension
        let next = url.deletingLastPathComponent().appending(path: directory || Self.extensions.contains((clean as NSString).pathExtension.lowercased()) ? clean : "\(clean).\(ending)")
        guard next.lastPathComponent != url.lastPathComponent else { return }
        open.forEach { $0.save() }
        let before = Self.notes(under: root)
        do { try FileManager.default.moveItem(at: url, to: next) } catch { message = error.localizedDescription; return }
        for note in open where note.url == url || note.url.path.hasPrefix(url.path + "/") {
            note.moved(to: URL(filePath: next.path + note.url.path.dropFirst(url.path.count)))
        }
        for index in recents.indices where recents[index].path == url.path || recents[index].path.hasPrefix(url.path + "/") {
            recents[index].path = next.path + recents[index].path.dropFirst(url.path.count)
            if let mark = try? URL(filePath: recents[index].path).bookmarkData() { recents[index].bookmark = mark }
        }
        keepRecents()
        relink(before, from: url, to: next)
        refresh()
    }

    private func relink(_ before: [URL], from: URL, to: URL) {
        let base = root.path + "/"
        func relative(_ url: URL) -> String { url.path.hasPrefix(base) ? String(url.path.dropFirst(base.count)) : url.lastPathComponent }
        guard from.path.hasPrefix(base) else { return }
        let paths = before.map(relative), old = relative(from), new = relative(to), root = root
        let opened = Dictionary(open.map { ($0.url.path, $0) }) { a, _ in a }
        // Notes open now change in place, so their undo and their place stay.
        let texts = opened.mapValues(\.text)
        DispatchQueue.global(qos: .userInitiated).async {
            for path in paths where ["md", "markdown", "mdown"].contains((path as NSString).pathExtension.lowercased()) || texts[base + path] != nil {
                let now = path == old ? new : path.hasPrefix(old + "/") ? new + path.dropFirst(old.count) : path
                let url = root.appending(path: now)
                guard let text = texts[url.path] ?? (try? String(contentsOf: url, encoding: .utf8)),
                      let made = (Core.json("relink", ["paths": paths, "from": old, "to": new, "notes": [[path, text]]]) as? [Any])?.first as? String else { continue }
                if texts[url.path] != nil { DispatchQueue.main.async { opened[url.path]?.replaceText(made) } } else { try? Data(made.utf8).write(to: url, options: .atomic) }
            }
        }
    }

    // MARK: Notes

    @discardableResult
    func openNote(_ url: URL, place: Int? = nil) -> NoteDocument? {
        let url = url.standardizedFileURL
        if let known = open.first(where: { $0.url.path == url.path }) {
            if let place { known.jump = place }
            open.removeAll { $0 === known }
            open.insert(known, at: 0)
            remember(known)
            return known
        }
        do {
            let note = try NoteDocument(url)
            if let old = recents.first(where: { $0.path == url.path }) {
                note.mode = old.mode
                if AppSettings.shared.restorePosition { note.place = min(old.place, (note.text as NSString).length) }
            }
            if let place { note.place = place }
            open.insert(note, at: 0)
            if open.count > 12, let old = open.last, !old.dirty { old.close(); open.removeLast() }
            remember(note)
            return note
        } catch {
            message = String(localized: "\(url.lastPathComponent) could not be opened: \(error.localizedDescription)")
            return nil
        }
    }
    func openRecent(_ recent: RecentNote) -> NoteDocument? {
        guard let url = Self.resolve(recent.bookmark) else {
            message = String(localized: "\(recent.name) is no longer there")
            return nil
        }
        return openNote(url)
    }
    func close(_ note: NoteDocument) {
        note.settle()
        remember(note)
        note.close()
        open.removeAll { $0 === note }
        closed.removeAll { $0 == note.url }
        closed = Array(([note.url] + closed).prefix(12))
    }

    func remember(_ note: NoteDocument) {
        guard let mark = try? note.url.bookmarkData() else { return }
        let old = recents.first { $0.path == note.url.path }
        recents.removeAll { $0.path == note.url.path }
        recents.insert(RecentNote(bookmark: mark, path: note.url.path, opened: .now, pinned: old?.pinned ?? false, place: note.place, mode: note.mode), at: 0)
        if recents.count > 100 { recents.removeLast(recents.count - 100) }
        keepRecents()
    }
    func pin(_ recent: RecentNote) {
        guard let index = recents.firstIndex(of: recent) else { return }
        recents[index].pinned.toggle()
        keepRecents()
    }
    func forget(_ recent: RecentNote) { recents.removeAll { $0.id == recent.id }; keepRecents() }
    func clearRecents(all: Bool) { recents.removeAll { all || !$0.pinned }; keepRecents() }
    private func keepRecents() { if let data = try? JSONEncoder().encode(recents) { try? data.write(to: Self.recentFile, options: .atomic) } }

    /// The note a link or `[[name]]` in `note` means.
    func resolve(_ target: String, from note: NoteDocument) -> URL? {
        let path = (target.components(separatedBy: "#")[0]).removingPercentEncoding ?? target
        guard !path.isEmpty else { return nil }
        let near = note.url.deletingLastPathComponent().appending(path: path).standardizedFileURL
        for url in [near, near.appendingPathExtension("md"), near.appendingPathExtension("reze")] where Self.extensions.contains(url.pathExtension.lowercased()) && FileManager.default.fileExists(atPath: url.path) { return url }
        let base = root.path + "/"
        let paths = Self.notes(under: root).map { String($0.path.dropFirst(base.count)) }
        let folder = note.url.path.hasPrefix(base) ? (String(note.url.path.dropFirst(base.count)) as NSString).deletingLastPathComponent : nil
        var request: [String: Any] = ["paths": paths, "query": path]
        if let folder { request["folder"] = folder }
        guard let at = (Core.json("notesNamed", request) as? [Int])?.first, paths.indices.contains(at) else { return nil }
        return root.appending(path: paths[at])
    }
}
