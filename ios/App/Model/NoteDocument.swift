import SwiftUI

/// An open note: its text, its pictures and where it is read.
@Observable
final class NoteDocument: Identifiable {
    private(set) var url: URL
    /// The Markdown, without what a portable note wraps around it.
    private(set) var text: String
    private(set) var portable: Bool
    var mode = "reader"
    /// The first character on screen (UTF-16), kept across modes and starts.
    @ObservationIgnored var place = 0
    /// Set to go to a place; the page clears it.
    var jump: Int?
    private(set) var dirty = false
    /// The file changed elsewhere while this note had changes of its own.
    private(set) var conflicted = false
    /// Counts texts that came from outside the editor, so it takes them in.
    private(set) var revision = 0
    @ObservationIgnored var folds: [String: Int] = [:]

    @ObservationIgnored private var assets: [String: String] = [:]
    @ObservationIgnored private var compressed = true
    @ObservationIgnored private var bom = false
    @ObservationIgnored private var saved: String
    @ObservationIgnored private var stamp: Date?
    @ObservationIgnored private var waiting: DispatchWorkItem?
    @ObservationIgnored private var reached = false

    /// Names this open note to an agent.
    @ObservationIgnored let key = UUID().uuidString.lowercased()
    var id: ObjectIdentifier { ObjectIdentifier(self) }
    var name: String { url.deletingPathExtension().lastPathComponent }

    init(_ url: URL) throws {
        self.url = url
        reached = url.startAccessingSecurityScopedResource()
        let data = try Self.read(url)
        let note = try JSONSerialization.jsonObject(with: Core.call("openNote", ["extension": url.pathExtension], blob: data)) as? [String: Any] ?? [:]
        var markdown = note["markdown"] as? String ?? ""
        // Swift's own storage; what comes out of JSON is slow to walk.
        markdown.makeContiguousUTF8()
        text = markdown
        saved = markdown
        assets = note["assets"] as? [String: String] ?? [:]
        portable = note["assets"] != nil
        compressed = note["compressed"] as? Bool ?? true
        bom = note["bom"] as? Bool ?? false
        stamp = Self.changed(url)
        if let draft = Drafts.kept(url), draft != markdown { text = draft; dirty = true } else { Drafts.clear(url) }
    }

    /// Leaving the note or the app: saved, or with autosave off kept as a draft.
    func settle() { if AppSettings.shared.autosave { save() } else if dirty { Drafts.keep(url, text) } }
    /// Changes given up; Settings can still bring them back.
    func discard() { if dirty { Drafts.drop(url, text); text = saved; dirty = false } }
    func close() { settle(); if reached { url.stopAccessingSecurityScopedResource(); reached = false } }

    private static func read(_ url: URL) throws -> Data {
        var data = Data(), failed: Error?, coordination: NSError?
        NSFileCoordinator().coordinate(readingItemAt: url, options: .withoutChanges, error: &coordination) { at in
            do { data = try Data(contentsOf: at) } catch { failed = error }
        }
        if let error = failed ?? coordination { throw error }
        return data
    }
    private static func changed(_ url: URL) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: url.path))?[.modificationDate] as? Date
    }

    // MARK: Text

    /// The editor's text, saved a moment after typing stops.
    func edited(_ next: String) {
        guard next != text else { return }
        text = next
        dirty = text != saved
        waiting?.cancel()
        guard dirty else { return }
        // Not to be saved by itself: kept as a draft, in case iOS closes Reze.
        let saves = AppSettings.shared.autosave && !conflicted
        let work = DispatchWorkItem { [weak self] in guard let self else { return }; if saves { self.save() } else { Drafts.keep(self.url, self.text) } }
        waiting = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8, execute: work)
    }
    /// A change made outside the editor: a ticked task, links after a rename.
    func replaceText(_ next: String) { edited(next); revision += 1 }

    /// Ticks or unticks the task that starts at `place`.
    func tick(_ place: Int) {
        let all = text as NSString
        guard place <= all.length else { return }
        let range = all.lineRange(for: NSRange(location: place, length: 0))
        let line = all.substring(with: range).trimmingCharacters(in: .newlines)
        guard let next = Core.edit("task", ["line": line]) as? String else { return }
        replaceText(all.replacingCharacters(in: NSRange(location: range.location, length: (line as NSString).length), with: next))
    }

    func save(overwriting: Bool = false) {
        waiting?.cancel()
        waiting = nil
        guard dirty else { return }
        if !overwriting, let stamp, let now = Self.changed(url), abs(now.timeIntervalSince(stamp)) > 0.001 { conflicted = true; return }
        do {
            let data = try packed()
            var failed: Error?, coordination: NSError?
            NSFileCoordinator().coordinate(writingItemAt: url, options: .forReplacing, error: &coordination) { at in
                do { try data.write(to: at, options: .atomic) } catch { failed = error }
            }
            if let error = failed ?? coordination { throw error }
            saved = text
            dirty = false
            conflicted = false
            stamp = Self.changed(url)
            Drafts.clear(url)
        } catch { Library.shared.message = String(localized: "\(url.lastPathComponent) could not be saved: \(error.localizedDescription)") }
    }

    /// The note as its own kind of file.
    func packed() throws -> Data {
        if portable { return try Core.call("packNote", ["markdown": text, "assets": assets, "compressed": compressed]) }
        return Data(((bom ? "\u{feff}" : "") + text).utf8)
    }

    /// Takes the file's text in when it changed elsewhere.
    func refresh() {
        guard let now = Self.changed(url), let stamp, abs(now.timeIntervalSince(stamp)) > 0.001 else { return }
        if dirty { conflicted = true } else { reload() }
    }
    func reload() {
        guard let data = try? Self.read(url), let note = Core.json("openNote", ["extension": url.pathExtension], blob: data) as? [String: Any], let next = note["markdown"] as? String else { return }
        assets = note["assets"] as? [String: String] ?? [:]
        text = next
        saved = next
        dirty = false
        conflicted = false
        stamp = Self.changed(url)
        revision += 1
    }
    func moved(to next: URL) { url = next; stamp = Self.changed(next) }

    // MARK: Pictures

    /// The picture a link in this note names.
    func asset(_ target: String) -> Asset? {
        if target.hasPrefix("data:") {
            guard let comma = target.firstIndex(of: ","), target[..<comma].hasSuffix(";base64") else { return nil }
            return Self.held(target)
        }
        let plain = target.removingPercentEncoding ?? target
        if let held = assets[target] ?? assets[plain] ?? assets["assets/\(plain)"] { return Self.held(held) }
        let file = plain.hasPrefix("/") ? URL(filePath: plain) : url.deletingLastPathComponent().appending(path: plain.components(separatedBy: "?")[0])
        let path = file.standardizedFileURL.path
        guard FileManager.default.isReadableFile(atPath: path) else { return nil }
        let time = Self.changed(file)?.timeIntervalSince1970 ?? 0
        return Asset(url: file, data: { try? Data(contentsOf: file, options: .mappedIfSafe) }, isSvg: file.pathExtension.lowercased() == "svg", key: "\(path)|\(time)")
    }
    private static func held(_ value: String) -> Asset {
        Asset(url: nil, data: { value.firstIndex(of: ",").flatMap { Data(base64Encoded: String(value[value.index(after: $0)...]), options: .ignoreUnknownCharacters) } },
              isSvg: value.hasPrefix("data:image/svg"), key: "\(value.utf8.count)|\(value.hashValue)")
    }

    /// Whether the note's own file carries this picture.
    func holds(_ target: String) -> Bool { let plain = target.removingPercentEncoding ?? target; return assets[target] ?? assets[plain] ?? assets["assets/\(plain)"] != nil }

    /// Keeps a new picture with the note, and gives the target to link it by.
    func add(picture data: Data, named stem: String, ending: String) -> String? {
        let stamp = String(Int(Date().timeIntervalSince1970 * 1000), radix: 36)
        guard let name = Core.edit("assetName", ["stem": stem, "stamp": stamp, "extension": ending]) as? String else { return nil }
        let target = "assets/\(name)"
        if portable {
            guard let held = Core.json("assetData", ["name": target], blob: data) as? String else { return nil }
            assets[target] = held
            dirty = true
            return target
        }
        let folder = url.deletingLastPathComponent().appending(path: "assets")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try data.write(to: folder.appending(path: name))
            return target
        } catch { Library.shared.message = error.localizedDescription; return nil }
    }

    /// Every picture the note shows, by its target, as files in `folder`.
    func stage(in folder: URL, _ allowed: (String) -> Bool = { _ in true }) -> [String: [String]] {
        var out: [String: [String]] = [:]
        for source in Core.json("imageSources", ["markdown": text]) as? [String] ?? [] where !source.hasPrefix("data:") && !source.contains("://") && allowed(source) {
            guard let data = asset(source)?.data() else { continue }
            let place = folder.appending(path: source.removingPercentEncoding ?? source).standardizedFileURL
            guard place.path.hasPrefix(folder.standardizedFileURL.path + "/") else { continue }
            try? FileManager.default.createDirectory(at: place.deletingLastPathComponent(), withIntermediateDirectories: true)
            guard (try? data.write(to: place)) != nil else { continue }
            let types = ["svg": "image/svg+xml", "png": "image/png", "jpg": "image/jpeg", "jpeg": "image/jpeg", "gif": "image/gif", "webp": "image/webp", "avif": "image/avif"]
            out[source] = [types[place.pathExtension.lowercased()] ?? "image/png", place.path]
        }
        return out
    }
}
