import SwiftUI

/// Answers an AI client's requests about the notes open here. The tools and their
/// replies are Android's (`MainActivity.kt`, `RelayTools.kt`); the work is the shared core's.
@MainActor @Observable
final class Agent {
    static let shared = Agent()
    private(set) var pairing = Pairing.kept()
    private(set) var state = Relay.State.off
    var sharing = UserDefaults.standard.bool(forKey: "agentSharing") { didSet { UserDefaults.standard.set(sharing, forKey: "agentSharing"); connect() } }
    @ObservationIgnored let relay = Relay()
    /// What shows the note on screen.
    @ObservationIgnored weak var page: ReadPage?
    @ObservationIgnored weak var keeper: LiveKeeper?
    /// The latest export, for this connection only.
    @ObservationIgnored private var job: (id: String, file: URL?, format: String, bytes: Int, hash: String, failed: Bool, made: Date)?

    /// Connected while Reze is on screen, sharing is on and this device is paired.
    func connect() {
        relay.stop()
        guard sharing, let pairing else { state = .off; return }
        relay.start(pairing) { [weak self] in self?.state = $0 } answer: { [weak self] in
            guard let self else { throw CancellationError() }
            return try await self.answer($0)
        }
    }
    func pause() { relay.stop(); state = .off; drop() }

    func pair(_ file: [String: Any]) async throws {
        let made = try await relay.pair(file)
        do { try made.keep() } catch {
            _ = try? await relay.post(made.origin, "\(made.group)/remove", ["deviceId": made.device], bearer: made.key)
            throw error
        }
        pairing = made
        sharing = false
    }
    /// Leaves the relay; the keys here go whatever it answers. True when it confirmed.
    func leave() async -> Bool {
        guard let pairing else { return true }
        sharing = false
        drop()
        let reply = try? await relay.post(pairing.origin, "\(pairing.group)/remove", ["deviceId": pairing.device], bearer: pairing.key)
        Pairing.forget()
        self.pairing = nil
        return reply?["revoked"] as? Bool == true && reply?["groupId"] as? String == pairing.group
    }

    // MARK: Requests

    private func refuse(_ words: String) -> Core.Failure { Core.Failure(message: words) }
    private func whole(_ request: [String: Any], _ key: String, _ own: Int, _ range: ClosedRange<Int>) throws -> Int {
        guard let value = request[key] else { return own }
        guard let number = value as? Int, range.contains(number) else { throw refuse("Invalid \(key)") }
        return number
    }
    private func identity(_ note: NoteDocument) -> String { "tab:\(pairing?.device ?? "local"):main:\(note.key)" }
    private nonisolated static func revision(_ text: String) async -> String { await Task.detached { Relay.hash(Data(text.utf8)) }.value }
    /// The shared document operations, off the main thread.
    private nonisolated static func core(_ request: [String: Any], _ text: String) async throws -> [String: Any] {
        try await Task.detached {
            guard let out = try JSONSerialization.jsonObject(with: Core.call("agent", ["request": request, "content": text])) as? [String: Any] else { throw Core.Failure(message: "No answer") }
            if let error = out["error"] as? String, !error.isEmpty { throw Core.Failure(message: error) }
            return out["result"] as? [String: Any] ?? out
        }.value
    }

    private func answer(_ frame: [String: Any]) async throws -> [String: Any] {
        guard sharing, pairing != nil, let action = frame["action"] as? String else { throw refuse("Sharing is off") }
        let library = Library.shared
        switch action {
        case "list_tabs":
            var tabs: [[String: Any]] = []
            for note in library.open.prefix(100) {
                let active = note === Router.shared.current
                tabs.append(["id": identity(note), "tabId": identity(note), "name": note.url.lastPathComponent, "active": active, "saved": !note.dirty,
                             "mode": note.mode, "revision": await Self.revision(note.text)])
            }
            return ["tabs": tabs]
        case "list_notes", "search_notes": return try await notes(frame, search: action == "search_notes")
        case "open_note":
            guard let name = frame["noteId"] as? String, Self.allowed(name) else { throw refuse("Invalid note") }
            let root = library.root
            let files = await Task.detached { Library.notes(under: root) }.value
            guard sharing, root == library.root, let url = files.first(where: { Self.relative($0, root) == name }) else { throw refuse("No such note") }
            return try await opened(url, name, made: false)
        case "create_note":
            guard let name = frame["filename"] as? String, Self.allowed(name), !name.contains("/"), name.count <= 200, name.lowercased().hasSuffix(".md"),
                  let words = frame["content"] as? String, words.utf8.count <= 65_536 else { throw refuse("Invalid note") }
            let url = library.root.appending(path: name)
            try Data(words.utf8).write(to: url, options: .withoutOverwriting)
            library.refresh()
            return try await opened(url, name, made: true)
        case "job_status":
            guard let job, job.id == frame["jobId"] as? String else { throw refuse("No export on this connection") }
            if job.failed { return ["jobId": job.id, "phase": "failed"] }
            guard job.file != nil else { return ["jobId": job.id, "phase": "preparing"] }
            return ["jobId": job.id, "status": "completed", "phase": "completed", "filename": "note.\(job.format)", "format": job.format,
                    "mimeType": job.format == "pdf" ? "application/pdf" : "text/markdown", "bytes": job.bytes, "sha256": job.hash, "downloadable": true]
        case "export_chunk": return try chunk(frame)
        default: break
        }

        guard let tab = frame["tabId"] as? String, let note = library.open.first(where: { identity($0) == tab }) else { throw refuse("The requested tab is not open on this device") }
        let text = note.text, revision = await Self.revision(text), supplied = (frame["expectedRevision"] as? String)?.lowercased()
        if let supplied, supplied != revision { throw refuse("Revision conflict: the note changed; read it again before editing") }
        let base: [String: Any] = ["tabId": tab, "revision": revision, "sourceLength": text.unicodeScalars.count]
        func with(_ more: [String: Any]) -> [String: Any] { base.merging(more) { $1 } }
        switch action {
        case "read_tab", "search_tab": return with(try await Self.core(frame, text))
        case "patch_tab":
            guard supplied != nil, let changes = frame["operations"] as? [Any], changes.count <= 100, try JSONSerialization.data(withJSONObject: changes).count <= 65_536 else { throw refuse("A patch needs a revision and operations") }
            var result = try await Self.core(frame, text)
            guard let next = result.removeValue(forKey: "patchedContent") as? String else { throw refuse("Nothing to change") }
            let after = await Self.revision(next)
            guard sharing, note.text == text, library.open.contains(where: { $0 === note }) else { throw refuse("Revision conflict: the note changed") }
            note.replaceText(next)
            result["revision"] = after
            return with(result)
        case "get_context":
            return with(try await context(note, frame))
        case "render_tab":
            let width = try whole(frame, "width", 1200, 1...1600), around = try await context(note, frame)
            guard let view = pane(of: note) else { throw refuse("The note is not on screen") }
            let picture = Self.capture(view, width: CGFloat(width)), jpeg = frame["imageFormat"] as? String == "jpeg"
            return with(try await Self.encode(picture, jpeg: jpeg)).merging(["metadata": ["tabId": tab, "mode": note.mode, "reading": around["reading"] ?? [:], "selection": around["selection"] ?? [:]]]) { $1 }
        case "list_figures":
            let offset = try whole(frame, "offset", 0, 0...20_000_000), limit = min(try whole(frame, "limit", 20, 1...12_000), 40)
            var page = try await Self.core(["action": "list_diagrams", "offset": offset, "limit": limit], text)
            let rows = (page["diagrams"] as? [[String: Any]] ?? []).map { $0.filter { $0.key != "assetReference" } }
            let end = offset + rows.count
            page = ["figures": rows, "nextOffset": end < page["total"] as? Int ?? 0 ? end : NSNull()]
            return with(page)
        case "get_figure":
            guard supplied != nil, let id = frame["figureId"] as? String, (1...128).contains(id.count) else { throw refuse("Invalid figure") }
            let made = try await figure(note, Self.core(["action": "diagram_source", "diagramId": id, "expectedRevision": revision], text), width: try whole(frame, "width", 1200, 64...1600))
            return with(made).merging(["diagramId": id]) { $1 }
        case "export":
            guard supplied != nil, let format = frame["format"] as? String, ["pdf", "md"].contains(format), let id = frame["requestId"] as? String else { throw refuse("Invalid export") }
            if let job, job.file == nil, !job.failed { throw refuse("Finish the current export before starting another") }
            export(note, text, format, id)
            return with(["accepted": true, "jobId": id])
        default: throw refuse("This action is not supported")
        }
    }

    // MARK: The folder

    private nonisolated static func relative(_ url: URL, _ root: URL) -> String {
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path + "/", path = url.standardizedFileURL.resolvingSymlinksInPath().path
        return path.hasPrefix(base) ? String(path.dropFirst(base.count)) : ""
    }
    /// A plain name below the open folder: nothing hidden, nothing that climbs out.
    nonisolated static func allowed(_ name: String) -> Bool {
        (1...1024).contains(name.count) && !name.hasPrefix("~") && !name.unicodeScalars.contains { $0 == "\\" || $0 == ":" || CharacterSet.controlCharacters.contains($0) } &&
            name.components(separatedBy: "/").allSatisfy { !$0.trimmingCharacters(in: .whitespaces).isEmpty && !$0.hasPrefix(".") && !$0.hasSuffix(".") && !$0.hasSuffix(" ") } &&
            Library.extensions.contains((name as NSString).pathExtension.lowercased())
    }
    private func opened(_ url: URL, _ name: String, made: Bool) async throws -> [String: Any] {
        let shown = Router.shared.current
        guard let note = Library.shared.openNote(url) else { throw refuse("This note could not be opened") }
        if shown == nil { Router.shared.open(note) } else if shown !== note { Router.shared.swap(note) }
        return ["tabId": identity(note), "noteId": name, "revision": await Self.revision(note.text), "created": made]
    }
    private func notes(_ request: [String: Any], search: Bool) async throws -> [String: Any] {
        let root = Library.shared.root, from = try whole(request, "offset", 0, 0...20_000_000), limit = min(try whole(request, "limit", 20, 1...12_000), 40)
        let query = request["query"] as? String ?? ""
        if search, !(1...500).contains(query.count) { throw refuse("Invalid query") }
        let open = Dictionary(Library.shared.open.map { ($0.url.path, $0.text) }) { a, _ in a }
        let found = await Task.detached { () -> [String: Any] in
            let files = Library.notes(under: root).map { ($0, Self.relative($0, root)) }.filter { Self.allowed($0.1) }.sorted { $0.1 < $1.1 }
            let start = min(from, files.count), end = min(files.count, start + limit)
            var rows: [[String: Any]] = [], skipped = 0
            for (url, name) in files[start..<end] {
                guard search else { rows.append(["noteId": name]); continue }
                let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
                guard let text = open[url.path] ?? (size > 20_000_000 ? nil : (try? Data(contentsOf: url)).flatMap({ Core.json("noteText", ["extension": url.pathExtension], blob: $0) as? String })) else { skipped += 1; continue }
                let hits = try? await Self.core(["action": "search_tab", "query": query, "limit": 1, "context": 90], text)
                if let first = (hits?["matches"] as? [[String: Any]])?.first { rows.append(["noteId": name, "snippet": first["text"] ?? ""]) }
            }
            return ["notes": rows, "skipped": skipped, "truncated": files.count >= 20_000, "nextOffset": end < files.count ? end : NSNull()]
        }.value
        guard sharing, root == Library.shared.root else { throw refuse("The folder changed") }
        return found
    }

    // MARK: What is on screen

    private func pane(of note: NoteDocument) -> UIView? {
        guard note === Router.shared.current else { return nil }
        if note.mode == "reader" || note.mode == "split", let page, page.window != nil { return page }
        return keeper?.view.window == nil ? nil : keeper?.view
    }
    private func context(_ note: NoteDocument, _ request: [String: Any]) async throws -> [String: Any] {
        guard let view = pane(of: note) else { throw refuse("This action needs the note on screen") }
        let text = note.text, all = text as NSString
        var from = 0, to = min(all.length, 2000), selected = ""
        if let page = view as? ReadPage { (from, to) = (page.topPlace(), page.bottomPlace()); selected = page.selection.selectedWords } else if let view = view as? UITextView {
            let box = CGRect(origin: view.contentOffset, size: view.bounds.size).inset(by: view.adjustedContentInset)
            let range = view.layoutManager.characterRange(forGlyphRange: view.layoutManager.glyphRange(forBoundingRect: box, in: view.textContainer), actualGlyphRange: nil)
            (from, to) = (range.location, NSMaxRange(range))
            if view.textStorage.length >= NSMaxRange(view.selectedRange) { selected = (view.textStorage.string as NSString).substring(with: view.selectedRange) }
        }
        func scalars(_ place: Int) -> Int {
            let end = min(max(place, 0), all.length)
            return all.substring(to: end == all.length ? end : all.rangeOfComposedCharacterSequence(at: end).location).unicodeScalars.count
        }
        var query: [String: Any] = ["action": "get_context", "visibleStart": scalars(from), "visibleEnd": scalars(max(from, to))]
        query["limit"] = request["limit"]
        let frame = view.convert(view.bounds, to: nil), window = view.window?.bounds.size ?? .zero
        return try await Self.core(query, text).merging(["mode": note.mode, "zoom": 1, "selection": ["text": String(selected.prefix(2000))],
            "viewport": ["x": frame.minX, "y": frame.minY, "width": frame.width, "height": frame.height, "viewportWidth": window.width, "viewportHeight": window.height,
                         "devicePixelRatio": view.traitCollection.displayScale]]) { $1 }
    }
    private static func capture(_ view: UIView, width: CGFloat) -> UIImage {
        let settings = AppSettings.shared, size = view.bounds.size, format = UIGraphicsImageRendererFormat()
        format.scale = min(max(width, 320) / max(size.width, 1), view.traitCollection.displayScale)
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image {
            settings.palette(settings.mode(dark: view.traitCollection.userInterfaceStyle == .dark)).surface.ui.setFill()
            $0.fill(CGRect(origin: .zero, size: size))
            view.drawHierarchy(in: CGRect(origin: .zero, size: size), afterScreenUpdates: false)
        }
    }
    /// A PNG, or a JPEG on white, shrunk until it fits a reply.
    private nonisolated static func encode(_ picture: UIImage, jpeg: Bool) async throws -> [String: Any] {
        try await Task.detached {
            var width = picture.size.width * picture.scale, height = picture.size.height * picture.scale
            while width >= 64 {
                let format = UIGraphicsImageRendererFormat()
                format.scale = 1
                format.opaque = jpeg
                let box = CGRect(x: 0, y: 0, width: width.rounded(), height: max(height.rounded(), 1)), renderer = UIGraphicsImageRenderer(size: box.size, format: format)
                func draw(_ context: UIGraphicsImageRendererContext) { if jpeg { UIColor.white.setFill(); context.fill(box) }; picture.draw(in: box) }
                let data = jpeg ? renderer.jpegData(withCompressionQuality: 0.9, actions: draw) : renderer.pngData(actions: draw)
                if data.count <= 3_500_000 { return ["mime_type": jpeg ? "image/jpeg" : "image/png", "data": data.base64EncodedString(), "width": Int(box.width), "height": Int(box.height)] }
                (width, height) = (width * 0.8, height * 0.8)
            }
            throw Core.Failure(message: "The image exceeds the safe transfer limit")
        }.value
    }

    private func figure(_ note: NoteDocument, _ found: [String: Any], width: Int) async throws -> [String: Any] {
        let settings = AppSettings.shared, style = ReadStyle.make(settings, settings.palette(.light)), kind = found["kind"] as? String ?? "", words = found["source"] as? String ?? ""
        let source: Pictures.Source
        switch kind {
        case "svg": source = .svg(words)
        case "mermaid": source = .mermaid(words)
        case "reze-tree", "reze-diagram", "reze-chart":
            guard let svg = Core.edit("diagramSvg", ["kind": kind, "text": words]) as? String else { throw refuse("Could not draw this diagram") }
            source = .svg(svg)
        case "image":
            guard let target = found["url"] as? String, let asset = Self.shareable(target, note) ? note.asset(target) : nil else { throw refuse("This picture is not shared") }
            source = .file(asset)
        default: throw refuse("Unsupported figure")
        }
        guard let drawn = await Task.detached(operation: { Pictures.load(source, style, width: CGFloat(width) / style.display, body: 0) }).value else { throw refuse("Could not draw this figure") }
        return try await Self.encode(UIImage(cgImage: drawn.image), jpeg: false)
    }
    /// Pictures an AI client may see: inside the note itself, or by a plain path beside it and in the open folder.
    nonisolated static func shareable(_ target: String, _ note: NoteDocument) -> Bool {
        if target.hasPrefix("data:") { return true }
        let path = target.removingPercentEncoding ?? target
        guard !path.contains("\\"), !path.contains(":"), path.components(separatedBy: "/").allSatisfy({ !$0.isEmpty && !$0.hasPrefix(".") }) else { return false }
        if note.holds(target) { return true }
        return !relative(note.url.deletingLastPathComponent().appending(path: path.components(separatedBy: "?")[0]), Library.shared.root).isEmpty
    }

    // MARK: Exports

    private func drop() { if let file = job?.file { try? FileManager.default.removeItem(at: file.deletingLastPathComponent().deletingLastPathComponent()) }; job = nil }
    private func export(_ note: NoteDocument, _ text: String, _ format: String, _ id: String) {
        drop()
        job = (id, nil, format, 0, "", false, .now)
        let work = Exporter.Work(note, markdown: text, format: format) { Self.shareable($0, note) }
        Task {
            let made = await Task.detached { () -> (URL, Int, String)? in
                guard let file = try? work.run(), let data = try? Data(contentsOf: file, options: .mappedIfSafe), data.count <= 128 << 20 else { return nil }
                return (file, data.count, Relay.hash(data))
            }.value
            guard job?.id == id else { return }
            if let made { (job!.file, job!.bytes, job!.hash, job!.made) = (made.0, made.1, made.2, .now) } else { job!.failed = true }
        }
    }
    private func chunk(_ request: [String: Any]) throws -> [String: Any] {
        guard let job, job.id == request["jobId"] as? String, let file = job.file, job.made.timeIntervalSinceNow > -600 else { throw refuse("This export is no longer here") }
        let offset = try whole(request, "offset", 0, 0...job.bytes), limit = try whole(request, "limit", 262_144, 1...524_288)
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        try handle.seek(toOffset: UInt64(offset))
        let part = try handle.read(upToCount: limit) ?? Data(), next = offset + part.count
        return ["jobId": job.id, "filename": "note.\(job.format)", "format": job.format, "mimeType": job.format == "pdf" ? "application/pdf" : "text/markdown", "bytes": job.bytes, "sha256": job.hash,
                "offset": offset, "nextOffset": next < job.bytes ? next : NSNull(), "body": part.base64EncodedString()]
    }
}
