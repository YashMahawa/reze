import Foundation

/// Words not yet in their file, when autosave is off: kept so that nothing typed
/// is lost when iOS closes Reze, and once more after "Don't save".
enum Drafts {
    struct Draft: Codable { let path: String; let text: String }
    private static func folder(_ name: String) -> URL {
        let dir = URL.applicationSupportDirectory.appending(path: name)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
    private static func file(_ url: URL) -> URL {
        folder("drafts").appending(path: "\(key(url).utf8.reduce(UInt64(14695981039346656037)) { ($0 ^ UInt64($1)) &* 1099511628211 }).json")
    }
    /// The note's path; one in Reze's own folder without where that folder is, as an update moves it.
    private static func key(_ url: URL) -> String {
        let own = URL.documentsDirectory.standardizedFileURL.path + "/", path = url.standardizedFileURL.path
        return path.hasPrefix(own) ? "Documents/" + path.dropFirst(own.count) : path
    }
    static func keep(_ url: URL, _ text: String) { try? JSONEncoder().encode(Draft(path: key(url), text: text)).write(to: file(url), options: .atomic) }
    static func kept(_ url: URL) -> String? {
        (try? Data(contentsOf: file(url))).flatMap { try? JSONDecoder().decode(Draft.self, from: $0) }.flatMap { $0.path == key(url) ? $0.text : nil }
    }
    static func clear(_ url: URL) { try? FileManager.default.removeItem(at: file(url)) }

    /// Changes given up with "Don't save".
    static func drop(_ url: URL, _ text: String) {
        try? JSONEncoder().encode(Draft(path: key(url), text: text)).write(to: folder("deleted-drafts").appending(path: "\(UUID().uuidString).json"), options: .atomic)
        clear(url)
    }
    /// The newest of them, as a note of its own in the open folder.
    static func recover() -> URL? {
        func age(_ url: URL) -> Date { (try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast }
        let all = ((try? FileManager.default.contentsOfDirectory(at: folder("deleted-drafts"), includingPropertiesForKeys: [.contentModificationDateKey])) ?? []).sorted { age($0) > age($1) }
        guard let last = all.first, let data = try? Data(contentsOf: last), let draft = try? JSONDecoder().decode(Draft.self, from: data) else { return nil }
        let name = (draft.path as NSString).lastPathComponent as NSString
        let url = Library.free(name.deletingPathExtension + " (" + String(localized: "recovered") + ")", "md", in: Library.shared.root)
        guard (try? Data(draft.text.utf8).write(to: url, options: .withoutOverwriting)) != nil else { return nil }
        try? FileManager.default.removeItem(at: last)
        Library.shared.refresh()
        return url
    }
}
