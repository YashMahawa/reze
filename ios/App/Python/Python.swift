import CryptoKit
import SwiftUI
import WebKit

/// What a cell printed and drew.
struct PythonResult: Equatable { var stdout = "", stderr = "", figures: [String] = [], ok = false, missing: String?, stopped = false }
/// A code cell on the page.
struct PythonCell: Equatable {
    var running = false
    /// What it waits for, while it runs.
    var note = ""
    var result: PythonResult?
    /// A package being added for it.
    var installing: String?
    var failed: String?
}

/// Python for code cells: Pyodide, fetched once when a cell is first run, in a
/// web worker that can always be stopped. Nothing here draws a note.
@MainActor @Observable
final class Python: NSObject {
    static let shared = Python()
    static let version = "314.0.8"
    /// Pyodide's own files, with their size and SHA-256.
    private static let core: [(name: String, size: Int64, hash: String)] = [
        ("pyodide.mjs", 17758, "1bb8cc14f9405aaa7cd4e00c12edd0a8539de9cc026618d6ee5a9663f367dc70"),
        ("pyodide.asm.mjs", 1_250_259, "22514b8be6980e28a02c8b1d6387ce8dfe666fc4edf8d547cff5dce29ff4d972"),
        ("pyodide.asm.wasm", 9_597_892, "e14d49ceca9b4a0e274ea918f3a898de2d3880b6e5573a6cfe1a2267ecc70329"),
        ("python_stdlib.zip", 2_545_550, "2bd3394a145bfbbe5bbc9d9d6ab9136abbb986c6fef6c142b3a2962227aa5c28"),
        ("pyodide-lock.json", 119_077, "5dc2fc119108bc148c7457dc86e7675b5c87e1cafd420b9c34c1eaef7b36c010"),
    ]
    private static let source = "https://cdn.jsdelivr.net/pyodide/v\(version)/full/"
    static let popular = ["numpy", "pandas", "matplotlib", "sympy", "scipy", "seaborn"]
    nonisolated static let folder = URL.applicationSupportDirectory.appending(path: "python")

    enum Job { case install, update, remove }
    struct Outcome { let job: Job, name: String, ok: Bool, details: String }
    struct Package: Identifiable { let name: String, version: String, asked: Bool; var id: String { name } }
    private(set) var busy: (job: Job, name: String)?
    private(set) var outcome: Outcome?
    private(set) var packages: [Package] = []

    /// What the reader asked for, and every package that needs, as Pyodide's lock file lists them.
    private struct Site: Codable { var version = "", asked: [String] = [], packages: [String: Data] = [:] }
    private var site = Site()
    @ObservationIgnored private var web: WKWebView?
    @ObservationIgnored private var ready: [CheckedContinuation<Void, Never>] = []
    @ObservationIgnored private var loaded = false
    @ObservationIgnored private var waiting: [Int: CheckedContinuation<String, Error>] = [:]
    @ObservationIgnored private var count = 0
    @ObservationIgnored private var fetching: Task<Void, Error>?
    @ObservationIgnored private var share = 0

    struct Problem: LocalizedError { let words: String; var errorDescription: String? { words } }

    override init() {
        super.init()
        if let data = try? Data(contentsOf: Self.folder.appending(path: "site.json")), let kept = try? JSONDecoder().decode(Site.self, from: data) { site = kept }
        list()
    }
    var isHere: Bool { site.version == Self.version }

    // MARK: Running

    /// Runs `code`; `note` hears what it waits for.
    func run(_ code: String, note: @escaping (String) -> Void) async -> PythonResult {
        do {
            try await fetch(note)
            note(String(localized: "Running…"))
            let text = try await ask(["op": "run", "code": code, "plot": Core.edit("plotDefaults") as? String ?? ""])
            guard let made = try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else { throw Problem(words: String(localized: "Python failed")) }
            let figures = (made["images"] as? [String] ?? []).compactMap { $0.split(separator: ",").last.flatMap { Data(base64Encoded: String($0)) }.map { String(decoding: $0, as: UTF8.self) } }
            return PythonResult(stdout: made["stdout"] as? String ?? "", stderr: Self.own(made["stderr"] as? String ?? ""), figures: figures, ok: made["ok"] as? Bool ?? false, missing: (made["missing"] as? String).map(provider))
        } catch {
            let stopped = error is CancellationError || (error as? URLError)?.code == .cancelled
            return PythonResult(stderr: stopped ? "" : error.localizedDescription, ok: stopped, stopped: stopped)
        }
    }
    /// An error's trace without the lines about Reze's own runner.
    private static func own(_ trace: String) -> String {
        var skips = false
        return trace.components(separatedBy: "\n").filter { line in
            if line.hasPrefix("  File \"") { skips = line.contains("/reze_runner.py\"") } else if !line.hasPrefix("    ") { skips = false }
            return !skips
        }.joined(separator: "\n")
    }
    /// Ends whatever runs.
    func stop() {
        fetching?.cancel()
        halt()
        fail(CancellationError())
    }
    private func halt() { web?.evaluateJavaScript("stop()", completionHandler: nil) }
    private func fail(_ error: Error) {
        let all = waiting
        waiting = [:]
        all.values.forEach { $0.resume(throwing: error) }
    }
    /// The package a module comes in: `cv2` is in `opencv-python`.
    private func provider(_ module: String) -> String {
        guard let full = try? lock() else { return module }
        return full.first { ($0.value["imports"] as? [String])?.contains(module) ?? false }?.key ?? module
    }

    private func ask(_ message: [String: Any]) async throws -> String {
        await open()
        count += 1
        let id = count
        var message = message
        message["id"] = id
        guard let web, let data = try? JSONSerialization.data(withJSONObject: message) else { throw Problem(words: String(localized: "Python failed")) }
        return try await withCheckedThrowingContinuation { back in
            waiting[id] = back
            web.callAsyncJavaScript("send(JSON.parse(text))", arguments: ["text": String(decoding: data, as: UTF8.self)], in: nil, in: .page) { [weak self] result in
                if case .failure(let error) = result { self?.waiting.removeValue(forKey: id)?.resume(throwing: error) }
            }
            // As on Android: a cell has two minutes, a package longer.
            let limit: Double = message["op"] as? String == "run" ? 115 : 600
            DispatchQueue.main.asyncAfter(deadline: .now() + limit) { [weak self] in
                guard let self, let late = self.waiting.removeValue(forKey: id) else { return }
                self.halt()
                late.resume(throwing: Problem(words: String(localized: "Python took too long and was stopped.")))
            }
        }
    }
    private func open() async {
        if web == nil {
            let setup = WKWebViewConfiguration()
            setup.setURLSchemeHandler(PythonFiles(), forURLScheme: "reze-python")
            setup.userContentController.add(Ear(self), name: "python")
            setup.websiteDataStore = .nonPersistent()
            let made = WKWebView(frame: CGRect(x: 0, y: 0, width: 1, height: 1), configuration: setup)
            made.navigationDelegate = self
            made.alpha = 0
            made.isUserInteractionEnabled = false
            made.accessibilityElementsHidden = true
            // iOS slows a page that is in no window.
            (UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first)?.insertSubview(made, at: 0)
            web = made
            loaded = false
            made.load(URLRequest(url: URL(string: "reze-python://app/index.html")!))
        }
        if !loaded { await withCheckedContinuation { ready.append($0) } }
    }
    private func close() {
        web?.removeFromSuperview()
        web = nil
        loaded = false
        ready.forEach { $0.resume() }
        ready = []
    }
    /// The page's messages, without the page keeping Python alive.
    private final class Ear: NSObject, WKScriptMessageHandler {
        weak var python: Python?
        init(_ python: Python) { self.python = python }
        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let python, let body = message.body as? [String: Any], let id = body["id"] as? Int else { return }
            if id == 0 { return python.fail(Problem(words: body["error"] as? String ?? String(localized: "Python failed"))) }
            guard let back = python.waiting.removeValue(forKey: id) else { return }
            if let result = body["result"] as? String { back.resume(returning: result) } else { back.resume(throwing: Problem(words: body["error"] as? String ?? String(localized: "Python failed"))) }
        }
    }

    // MARK: Files

    /// Python itself, once.
    private func fetch(_ note: @escaping (String) -> Void) async throws {
        if isHere { return }
        if fetching == nil {
            fetching = Task {
                let asked = site.asked
                try? FileManager.default.removeItem(at: Self.folder)
                try FileManager.default.createDirectory(at: Self.folder, withIntermediateDirectories: true)
                var folder = Self.folder, values = URLResourceValues()
                values.isExcludedFromBackup = true
                try? folder.setResourceValues(values)
                site = Site()
                let total = Self.core.reduce(0) { $0 + $1.size }
                var before: Int64 = 0
                for file in Self.core {
                    share = Int(before * 100 / total)
                    try await Self.download(Self.source + file.name, to: file.name, hash: file.hash) { done in Task { @MainActor in self.share = Int((before + min(done, file.size)) * 100 / total) } }
                    before += file.size
                }
                site.version = Self.version
                try keep()
                // Reze came with a newer Python: what was installed is fetched again for it.
                for name in asked { try? await add(name) }
            }
        }
        let task = fetching!
        let ticks = Task { while !Task.isCancelled { note(String(localized: "Getting Python, once: \(share)%")); try? await Task.sleep(for: .milliseconds(250)) } }
        defer { ticks.cancel(); fetching = nil }
        try await task.value
    }
    private nonisolated static func download(_ address: String, to name: String, hash: String?, progress: (@Sendable (Int64) -> Void)? = nil) async throws {
        guard let url = URL(string: address), url.scheme == "https" else { throw Problem(words: String(localized: "Python failed")) }
        final class Watch: NSObject, URLSessionTaskDelegate {
            var seen: NSKeyValueObservation?
            let progress: (@Sendable (Int64) -> Void)?
            init(_ progress: (@Sendable (Int64) -> Void)?) { self.progress = progress }
            func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) { if let progress { seen = task.observe(\.countOfBytesReceived) { task, _ in progress(task.countOfBytesReceived) } } }
        }
        let (file, response) = try await URLSession.shared.download(from: url, delegate: Watch(progress))
        defer { try? FileManager.default.removeItem(at: file) }
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Problem(words: String(localized: "The download failed: \(url.lastPathComponent)")) }
        let data = try Data(contentsOf: file, options: .mappedIfSafe)
        if let hash, SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() != hash.lowercased() { throw Problem(words: String(localized: "The download was damaged: \(url.lastPathComponent)")) }
        try data.write(to: folder.appending(path: name), options: .atomic)
    }

    // MARK: Packages

    private func lock() throws -> [String: [String: Any]] {
        let all = try JSONSerialization.jsonObject(with: Data(contentsOf: Self.folder.appending(path: "pyodide-lock.json"))) as? [String: Any]
        return all?["packages"] as? [String: [String: Any]] ?? [:]
    }
    private static func plain(_ name: String) -> String { name.lowercased().replacing(/[-_.]+/, with: "-") }
    private func entry(_ name: String) -> [String: Any]? { site.packages[name].flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } }

    /// Runs a job from Settings or from a cell. True when it worked.
    @discardableResult func work(_ job: Job, _ name: String) async -> Bool {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, busy == nil else { return false }
        busy = (job, name)
        outcome = nil
        defer { busy = nil }
        do {
            try await fetch { _ in }
            if job == .remove { site.asked.removeAll { Self.plain($0) == Self.plain(name) } } else { try await add(name) }
            try keep()
            // The next run starts with the packages as they are now.
            stop()
            close()
            outcome = Outcome(job: job, name: name, ok: true, details: "")
            return true
        } catch {
            outcome = Outcome(job: job, name: name, ok: false, details: error.localizedDescription)
            return false
        }
    }
    private func add(_ spec: String) async throws {
        let full = try lock(), known = Dictionary(full.keys.map { (Self.plain($0), $0) }) { a, _ in a }
        var found: [String: [String: Any]] = [:], asked = spec
        if let name = known[Self.plain(spec)] {
            asked = name
            var next = [name]
            while let one = next.popLast() {
                let key = known[Self.plain(one)] ?? one
                guard found[key] == nil, let entry = full[key] else { continue }
                found[key] = entry
                next += entry["depends"] as? [String] ?? []
            }
        } else {
            // From PyPI: micropip works out what it needs, and names each file with its hash.
            guard let micropip = full["micropip"]?["file_name"] as? String, !micropip.isEmpty else { throw Problem(words: String(localized: "Python failed")) }
            let text = try await ask(["op": "find", "spec": spec, "base": Self.source])
            halt()
            guard let made = try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any], let names = made["names"] as? [String],
                  let listed = (made["lock"] as? [String: Any])?["packages"] as? [String: [String: Any]] else { throw Problem(words: String(localized: "Python failed")) }
            let keys = Dictionary(listed.keys.map { (Self.plain($0), $0) }) { a, _ in a }
            let gives = Dictionary((made["gives"] as? [String: [String]] ?? [:]).map { (Self.plain($0), $1) }) { a, _ in a }
            for name in names {
                guard let key = keys[Self.plain(name)], var entry = listed[key] else { continue }
                if (entry["imports"] as? [String] ?? []).isEmpty { entry["imports"] = gives[Self.plain(name)] ?? [name.replacing("-", with: "_")] }
                found[key] = entry
            }
            let bare = Self.plain(String(spec.prefix { $0.isLetter || $0.isNumber || "-_.".contains($0) }))
            guard let key = keys[bare], found[key] != nil else { throw Problem(words: String(localized: "No package named \(spec)")) }
            asked = key
        }
        for (name, var entry) in found {
            guard let file = entry["file_name"] as? String, let hash = entry["sha256"] as? String else { throw Problem(words: String(localized: "Python failed")) }
            let own = String(file.split(separator: "/").last ?? "")
            guard !own.isEmpty, own == PythonFiles.clean(own) else { throw Problem(words: String(localized: "Python failed")) }
            if !FileManager.default.fileExists(atPath: Self.folder.appending(path: own).path) || self.entry(name)?["sha256"] as? String != hash {
                try await Self.download(file.hasPrefix("https://") ? file : Self.source + own, to: own, hash: hash)
            }
            entry["file_name"] = own
            site.packages[name] = try JSONSerialization.data(withJSONObject: entry)
        }
        if !site.asked.contains(asked) { site.asked.append(asked) }
        try keep()
    }
    /// Writes down what is installed, and drops what nothing needs any more.
    private func keep() throws {
        let keys = Dictionary(site.packages.keys.map { (Self.plain($0), $0) }) { a, _ in a }
        var needed = Set<String>(), next = site.asked
        while let one = next.popLast() { if let key = keys[Self.plain(one)], needed.insert(key).inserted { next += entry(key)?["depends"] as? [String] ?? [] } }
        for name in site.packages.keys where !needed.contains(name) {
            if let file = entry(name)?["file_name"] as? String { try? FileManager.default.removeItem(at: Self.folder.appending(path: file)) }
            site.packages[name] = nil
        }
        var all = try JSONSerialization.jsonObject(with: Data(contentsOf: Self.folder.appending(path: "pyodide-lock.json"))) as? [String: Any] ?? [:]
        all["packages"] = Dictionary(uniqueKeysWithValues: site.packages.keys.compactMap { name in entry(name).map { (name, $0) } })
        try JSONSerialization.data(withJSONObject: all).write(to: Self.folder.appending(path: "lock.json"), options: .atomic)
        try JSONEncoder().encode(site).write(to: Self.folder.appending(path: "site.json"), options: .atomic)
        list()
    }
    private func list() { packages = site.packages.keys.sorted().map { Package(name: $0, version: entry($0)?["version"] as? String ?? "", asked: site.asked.contains($0)) } }
    /// Takes Python and its packages off the device.
    func erase() {
        stop()
        close()
        try? FileManager.default.removeItem(at: Self.folder)
        site = Site()
        list()
    }
    var bytes: Int64 {
        ((try? FileManager.default.contentsOfDirectory(at: Self.folder, includingPropertiesForKeys: [.fileSizeKey])) ?? []).reduce(0) { $0 + Int64((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) }
    }
}

extension Python: WKNavigationDelegate {
    func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) { loaded = true; ready.forEach { $0.resume() }; ready = [] }
    func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy { action.request.url?.scheme == "reze-python" ? .allow : .cancel }
    func webViewWebContentProcessDidTerminate(_ web: WKWebView) {
        close()
        fail(Problem(words: String(localized: "Python ran out of memory.")))
    }
}

/// Gives the page Reze's own files and those downloaded, and nothing else.
final class PythonFiles: NSObject, WKURLSchemeHandler {
    static func clean(_ name: String) -> String { String(name.filter { $0.isASCII && ($0.isLetter || $0.isNumber || "-_.+".contains($0)) }) }
    func webView(_ web: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url else { return }
        let name = Self.clean(url.lastPathComponent)
        let file: URL = switch name {
        case "index.html", "worker.mjs": Bundle.main.bundleURL.appending(path: "python/\(name)")
        case "reze_runner.py": Bundle.main.bundleURL.appending(path: name)
        default: Python.folder.appending(path: name)
        }
        guard let data = try? Data(contentsOf: file, options: .mappedIfSafe) else {
            task.didReceive(HTTPURLResponse(url: url, statusCode: 404, httpVersion: nil, headerFields: nil)!)
            return task.didFinish()
        }
        let kind = ["html": "text/html", "mjs": "text/javascript", "json": "application/json", "wasm": "application/wasm", "py": "text/plain"][file.pathExtension] ?? "application/octet-stream"
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": kind, "Content-Length": "\(data.count)", "Access-Control-Allow-Origin": "*"])!)
        task.didReceive(data)
        task.didFinish()
    }
    func webView(_ web: WKWebView, stop task: WKURLSchemeTask) {}
}
