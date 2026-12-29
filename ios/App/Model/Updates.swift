import CryptoKit
import SwiftUI
import UniformTypeIdentifiers

/// Published versions of Reze: found on GitHub, downloaded with pause and resume, checked against the signed list, kept in Downloads.
@MainActor @Observable
final class Updates {
    static let shared = Updates()
    enum State: Equatable { case idle, checking, latest, found, downloading, paused, ready }
    struct Release: Codable, Equatable { let version, name: String; let file, sums, signature: URL; let size: Int64 }

    private(set) var state = State.idle
    private(set) var release: Release?
    private(set) var done: Int64 = 0
    var problem: String?
    /// The finished file, where the reader can find it.
    private(set) var file: URL?
    var checkOnOpen: Bool { didSet { store.set(checkOnOpen, forKey: "updateCheck") } }
    var automatic: Bool { didSet { store.set(automatic, forKey: "updateAutomatic"); if automatic, state == .found { download() } } }
    var share: Double { release.map { $0.size > 0 ? min(Double(done) / Double($0.size), 1) : 0 } ?? 0 }
    var folderName: String {
        guard let name = folder()?.lastPathComponent else { return "Reze" }
        return name == "File Provider Storage" ? String(localized: "On My \(UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone")") : name
    }
    var hasFolder: Bool { store.data(forKey: "updateFolder") != nil }

    private let store = UserDefaults.standard
    private var work: Task<Void, Never>?
    private static let hosts: Set = ["api.github.com", "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"]
    nonisolated static let page = URL(string: "https://github.com/YashMahawa/reze/releases/latest")!
    private var latest: URL {
        #if DEBUG
        if let test = UserDefaults.standard.string(forKey: "updateServer") { return URL(string: test + "/latest")! }
        #endif
        return URL(string: "https://api.github.com/repos/YashMahawa/reze/releases/latest")!
    }
    private var trusted: Curve25519.Signing.PublicKey? {
        #if DEBUG
        if let test = UserDefaults.standard.string(forKey: "updateKey") { return Data(base64Encoded: test).flatMap { try? .init(rawRepresentation: $0) } }
        #endif
        return Bundle.main.url(forResource: "update-signing", withExtension: "pub").flatMap { try? String(contentsOf: $0, encoding: .utf8) }.flatMap { Data(base64Encoded: $0.trimmingCharacters(in: .whitespacesAndNewlines)) }.flatMap { try? .init(rawRepresentation: $0) }
    }
    private let parts = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appending(path: "updates")
    private var part: URL { parts.appending(path: "part") }
    private var record: URL { parts.appending(path: "part.json") }
    private struct Kept: Codable { var release: Release; var hash: String; var paused: Bool }
    private var current: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0" }

    private struct Failure: LocalizedError { let errorDescription: String?; init(_ words: String) { errorDescription = words } }

    private init() {
        checkOnOpen = store.object(forKey: "updateCheck") as? Bool ?? true
        automatic = store.bool(forKey: "updateAutomatic")
        try? FileManager.default.createDirectory(at: parts, withIntermediateDirectories: true)
        // A download cut short is offered again, from where it stopped.
        if let kept = kept(), Self.newer(kept.release.version, than: current) {
            release = kept.release
            done = size(part)
            state = done > 0 ? .paused : .found
        } else { drop() }
    }

    /// Reze came to the front: look for a version, or go on with what iOS interrupted.
    func appeared() {
        if state == .paused, kept()?.paused == false, automatic { return download() }
        guard checkOnOpen, state == .idle || state == .latest, Date.now.timeIntervalSince1970 - store.double(forKey: "updateChecked") > 6 * 3600 else { return }
        check(quietly: true)
    }

    func check(quietly: Bool = false) {
        guard state != .checking, state != .downloading else { return }
        let before = state
        state = .checking
        work = Task {
            do {
                let found = try await look()
                store.set(Date.now.timeIntervalSince1970, forKey: "updateChecked")
                if found == nil { release = nil; state = .latest; drop(); return }
                if found == release, before == .ready || before == .paused { state = before } else { release = found; done = 0; file = nil; drop(); state = .found }
                if automatic, state == .found { download() }
            } catch {
                state = before == .latest ? .idle : before
                if !quietly { problem = error.localizedDescription }
            }
        }
    }

    private func look() async throws -> Release? {
        struct Asset: Decodable { let name: String; let size: Int64; let browser_download_url: URL }
        struct Answer: Decodable { let tag_name: String; let draft, prerelease: Bool; let assets: [Asset] }
        let answer = try JSONDecoder().decode(Answer.self, from: try await read(latest, limit: 1_000_000))
        let version = answer.tag_name.hasPrefix("v") ? String(answer.tag_name.dropFirst()) : answer.tag_name
        guard !answer.draft, !answer.prerelease, Self.newer(version, than: current) else { return nil }
        func asset(_ name: String) throws -> Asset {
            guard let found = answer.assets.first(where: { $0.name == name }) else { throw Failure(String(localized: "Reze \(version) has no file for iPhone and iPad yet.")) }
            return found
        }
        let app = try asset("Reze-\(version)-ios.ipa")
        guard 1...536_870_912 ~= app.size else { throw Failure(String(localized: "The published file has a wrong size.")) }
        return Release(version: version, name: app.name, file: app.browser_download_url, sums: try asset("SHA256SUMS").browser_download_url, signature: try asset("SHA256SUMS.sig").browser_download_url, size: app.size)
    }

    func download() {
        guard let release, state != .downloading, state != .checking else { return }
        state = .downloading
        let hold = UIApplication.shared.beginBackgroundTask(withName: "update")
        work = Task {
            defer { UIApplication.shared.endBackgroundTask(hold) }
            do {
                try await fetch(release)
                state = .ready
            } catch {
                done = size(part)
                state = done > 0 ? .paused : .found
                if !Task.isCancelled, (error as? URLError)?.code != .cancelled { problem = error.localizedDescription }
            }
        }
    }
    func pause() {
        guard state == .downloading else { return }
        if var now = kept() { now.paused = true; keep(now) }
        work?.cancel()
    }

    private func fetch(_ release: Release) async throws {
        // An unsigned or wrongly signed release stops here, before the big file.
        let sums = try await read(release.sums, limit: 65_536), signature = try await read(release.signature, limit: 64)
        guard let trusted, trusted.isValidSignature(signature, for: sums) else { throw Failure(String(localized: "The update's signature does not match Reze's release key.")) }
        let lines = String(decoding: sums, as: UTF8.self).split(whereSeparator: \.isNewline).map { $0.split(separator: " ", maxSplits: 1).map { $0.trimmingCharacters(in: CharacterSet(charactersIn: " *")) } }
        guard let hash = lines.first(where: { $0.count == 2 && $0[1] == release.name })?[0].lowercased(), hash.count == 64 else { throw Failure(String(localized: "The release's checksum is missing.")) }
        if kept()?.hash != hash || size(part) > release.size { try? FileManager.default.removeItem(at: part) }
        keep(.init(release: release, hash: hash, paused: false))
        if !FileManager.default.fileExists(atPath: part.path) { FileManager.default.createFile(atPath: part.path, contents: nil) }
        done = size(part)
        if done < release.size {
            var request = request(release.file)
            if done > 0 { request.setValue("bytes=\(done)-", forHTTPHeaderField: "Range") }
            let (bytes, response) = try await Self.session.bytes(for: request)
            guard let answer = response as? HTTPURLResponse, answer.statusCode == 200 || answer.statusCode == 206, trustedHost(answer.url) else { throw Failure(String(localized: "The update server did not answer as expected.")) }
            let handle = try FileHandle(forWritingTo: part)
            defer { try? handle.close() }
            if answer.statusCode == 206 {
                guard answer.value(forHTTPHeaderField: "Content-Range")?.hasPrefix("bytes \(done)-") == true else { throw Failure(String(localized: "The update server resumed at the wrong place.")) }
                try handle.seekToEnd()
            } else { try handle.truncate(atOffset: 0); done = 0 }
            try await Self.write(bytes, to: handle, from: done, limit: release.size) { now in await MainActor.run { self.done = now } }
            done = size(part)
        }
        try Task.checkCancellation()
        guard done == release.size else { throw URLError(.networkConnectionLost) }
        let part = part
        guard try await Task.detached(operation: { try Self.hash(part) }).value == hash else { drop(); throw Failure(String(localized: "The download was damaged. Try again.")) }
        file = try publish(release.name)
        drop()
    }
    nonisolated private static func write(_ bytes: URLSession.AsyncBytes, to handle: FileHandle, from start: Int64, limit: Int64, _ tell: @escaping (Int64) async -> Void) async throws {
        var buffer = Data(), at = start
        buffer.reserveCapacity(1 << 18)
        // What came before a pause is kept, so the next try goes on from there.
        defer { try? handle.write(contentsOf: buffer) }
        for try await byte in bytes {
            buffer.append(byte)
            guard buffer.count == 1 << 18 else { continue }
            at += Int64(buffer.count)
            guard at <= limit else { buffer.removeAll(); throw URLError(.dataLengthExceedsMaximum) }
            try handle.write(contentsOf: buffer)
            buffer.removeAll(keepingCapacity: true)
            await tell(at)
        }
    }
    nonisolated private static func hash(_ file: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        var sha = SHA256()
        while let piece = try handle.read(upToCount: 1 << 20), !piece.isEmpty { sha.update(data: piece) }
        return sha.finalize().map { String(format: "%02x", $0) }.joined()
    }

    // MARK: Where it goes

    /// The folder chosen once, or nothing: iOS lets no app into Downloads unasked.
    private func folder() -> URL? {
        var stale = false
        guard let data = store.data(forKey: "updateFolder"), let url = try? URL(resolvingBookmarkData: data, bookmarkDataIsStale: &stale) else { return nil }
        if stale, let fresh = try? url.bookmarkData() { store.set(fresh, forKey: "updateFolder") }
        return url
    }
    func choose(_ url: URL) {
        let open = url.startAccessingSecurityScopedResource()
        defer { if open { url.stopAccessingSecurityScopedResource() } }
        if let data = try? url.bookmarkData() { store.set(data, forKey: "updateFolder") }
    }
    private func publish(_ name: String) throws -> URL {
        if let chosen = folder() {
            let open = chosen.startAccessingSecurityScopedResource()
            defer { if open { chosen.stopAccessingSecurityScopedResource() } }
            if let made = try? put(chosen.appending(path: name)) { return made }
        }
        return try put(Library.home.appending(path: name))
    }
    private func put(_ to: URL) throws -> URL {
        if FileManager.default.fileExists(atPath: to.path) { _ = try FileManager.default.replaceItemAt(to, withItemAt: { let copy = parts.appending(path: "copy"); try? FileManager.default.removeItem(at: copy); try FileManager.default.copyItem(at: part, to: copy); return copy }()) } else { try FileManager.default.copyItem(at: part, to: to) }
        return to
    }
    /// A copy any other app may open.
    func shareable() -> URL? {
        guard let file else { return nil }
        let chosen = folder(), open = chosen?.startAccessingSecurityScopedResource() ?? false
        defer { if open { chosen?.stopAccessingSecurityScopedResource() } }
        let copy = FileManager.default.temporaryDirectory.appending(path: file.lastPathComponent)
        try? FileManager.default.removeItem(at: copy)
        try? FileManager.default.copyItem(at: file, to: copy)
        return FileManager.default.fileExists(atPath: copy.path) ? copy : nil
    }

    // MARK: Small parts

    private static let session: URLSession = {
        let plan = URLSessionConfiguration.ephemeral
        plan.timeoutIntervalForRequest = 30
        plan.httpCookieStorage = nil
        return URLSession(configuration: plan)
    }()
    private func request(_ url: URL) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue("Reze-updater", forHTTPHeaderField: "User-Agent")
        request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        return request
    }
    private func trustedHost(_ url: URL?) -> Bool {
        #if DEBUG
        if let test = UserDefaults.standard.string(forKey: "updateServer"), url?.absoluteString.hasPrefix(test) == true { return true }
        #endif
        return url?.scheme == "https" && Self.hosts.contains(url?.host() ?? "")
    }
    private func read(_ url: URL, limit: Int) async throws -> Data {
        guard trustedHost(url) else { throw Failure(String(localized: "The update points to an unknown server.")) }
        let (data, response) = try await Self.session.data(for: request(url))
        guard let answer = response as? HTTPURLResponse, answer.statusCode == 200, trustedHost(answer.url), data.count <= limit else { throw Failure(String(localized: "The update server did not answer as expected.")) }
        return data
    }
    private func size(_ url: URL) -> Int64 { ((try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? NSNumber)?.int64Value ?? 0 }
    private func kept() -> Kept? { (try? Data(contentsOf: record)).flatMap { try? JSONDecoder().decode(Kept.self, from: $0) } }
    private func keep(_ now: Kept) { try? JSONEncoder().encode(now).write(to: record, options: .atomic) }
    private func drop() { for url in [part, record] { try? FileManager.default.removeItem(at: url) } }
    /// Major, minor, patch, then alpha < beta < rc < finished.
    nonisolated static func newer(_ a: String, than b: String) -> Bool {
        func parts(_ version: String) -> [Int]? {
            guard let m = version.wholeMatch(of: /(\d{1,9})\.(\d{1,9})\.(\d{1,9})(?:-(alpha|beta|rc)\.(\d{1,9}))?/) else { return nil }
            return [Int(m.1)!, Int(m.2)!, Int(m.3)!, ["alpha": 0, "beta": 1, "rc": 2][m.4.map(String.init) ?? ""] ?? 3, m.5.flatMap { Int($0) } ?? 0]
        }
        guard let a = parts(a), let b = parts(b) else { return false }
        return b.lexicographicallyPrecedes(a)
    }
}

/// Settings › About: the update, from finding it to handing it over for signing.
struct UpdateSection: View {
    @State private var updates = Updates.shared
    @State private var settings = AppSettings.shared
    @State private var choosing = false
    @State private var sharing: Sent?
    @State private var asking = false
    @State private var waiting = false
    @Environment(\.openURL) private var openURL
    struct Sent: Identifiable { let url: URL; var id: URL { url } }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 14) {
                    Image(systemName: symbol).font(.system(size: 22, weight: .semibold)).foregroundStyle(.tint).frame(width: 44, height: 44).background(.tint.opacity(0.14), in: .circle)
                        .contentTransition(.symbolEffect(.replace)).symbolEffect(.rotate, isActive: updates.state == .checking)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).font(.headline)
                        if let line { Text(line).font(.subheadline).foregroundStyle(.secondary).monospacedDigit().contentTransition(.numericText()) }
                    }
                    Spacer(minLength: 0)
                }
                if updates.state == .downloading || updates.state == .paused {
                    ProgressView(value: updates.share).tint(updates.state == .paused ? .secondary : settings.tint).animation(.smooth, value: updates.share)
                }
                action
            }.padding(.vertical, 6).animation(.snappy, value: updates.state)
        } footer: {
            if updates.state == .ready { Text("SideStore signs it with your own Apple Account and keeps your notes. Without SideStore, open the file in the app you installed Reze with.") }
        }
        Section {
            Toggle(isOn: $updates.checkOnOpen) { Glyph("Check when Reze opens", "clock.arrow.2.circlepath") }
            Toggle(isOn: $updates.automatic) { Glyph("Download by itself", "arrow.down.circle") }
            Button { choosing = true } label: { LabeledContent { Text(updates.folderName) } label: { Glyph("Save to", "folder") } }.buttonStyle(.plain)
            NavigationLink { SigningGuide() } label: { Glyph("Install and refresh without a computer", "checkmark.seal") }
        } header: { Text("Updates") }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { if case .success(let url) = $0 { updates.choose(url); if waiting { updates.download() } }; waiting = false }
        .alert("Choose your Downloads folder", isPresented: $asking) {
            Button("Choose") { waiting = true; choosing = true }
            Button("Keep in Reze's folder") { updates.download() }
        } message: { Text("iOS asks once before an app may save there. Reze remembers it.") }
        .alert("Update", isPresented: Binding { updates.problem != nil } set: { if !$0 { updates.problem = nil } }) { Button("OK") {} } message: { Text(updates.problem ?? "") }
        .sheet(item: $sharing) { ShareSheet(url: $0.url) }
    }

    private var symbol: String {
        switch updates.state { case .idle, .checking: "arrow.triangle.2.circlepath"; case .latest: "checkmark"; case .found: "sparkles"; case .downloading: "arrow.down"; case .paused: "pause.fill"; case .ready: "checkmark.seal.fill" }
    }
    private var title: LocalizedStringKey {
        let version = updates.release?.version ?? ""
        return switch updates.state {
        case .idle: "Updates"
        case .checking: "Checking…"
        case .latest: "Reze is up to date"
        case .found: "Reze \(version) is available"
        case .downloading: "Downloading Reze \(version)"
        case .paused: "Paused"
        case .ready: "Reze \(version) is ready"
        }
    }
    private var line: String? {
        func bytes(_ n: Int64) -> String { ByteCountFormatter.string(fromByteCount: n, countStyle: .file) }
        guard let release = updates.release else { return nil }
        switch updates.state {
        case .found: return bytes(release.size)
        case .downloading, .paused: return String(localized: "\(bytes(updates.done)) of \(bytes(release.size))")
        case .ready: return String(localized: "Saved in \(updates.folderName)")
        default: return nil
        }
    }
    @ViewBuilder private var action: some View {
        switch updates.state {
        case .idle, .checking, .latest: wide("Check for updates", "arrow.clockwise", quiet: true) { updates.check() }.disabled(updates.state == .checking)
        case .found: wide("Download", "arrow.down") { if updates.hasFolder { updates.download() } else { asking = true } }
        case .downloading: wide("Pause", "pause.fill", quiet: true) { updates.pause() }
        case .paused: wide("Resume", "play.fill") { updates.download() }
        case .ready:
            if let release = updates.release, let store = URL(string: "sidestore://install?url=\(release.file.absoluteString.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")"), UIApplication.shared.canOpenURL(store) {
                wide("Install with SideStore", "square.and.arrow.down.badge.checkmark") { openURL(store) }
                wide("Share the file", "square.and.arrow.up", quiet: true) { sharing = updates.shareable().map(Sent.init) }
            } else { wide("Open the file in…", "square.and.arrow.up") { sharing = updates.shareable().map(Sent.init) } }
        }
    }
    @ViewBuilder private func wide(_ name: LocalizedStringKey, _ icon: String, quiet: Bool = false, _ act: @escaping () -> Void) -> some View {
        let label = Label(name, systemImage: icon).font(.body.weight(.semibold)).frame(maxWidth: .infinity).frame(height: 30)
        if quiet { Button(action: act) { label }.buttonStyle(.glass) } else { Button(action: act) { label.foregroundStyle(settings.onTint) }.buttonStyle(.glassProminent) }
    }
}
/// How to keep Reze signed at no cost, once the first install is done.
struct SigningGuide: View {
    @Environment(\.openURL) private var openURL
    var body: some View {
        ThemedForm {
            Section {
                step(1, "Install SideStore once", "This is the only step with a computer: Windows, Mac or Linux. SideStore's page shows how, with your own free Apple Account.")
                step(2, "Set up its connection", "Install WireGuard from the App Store and add the settings SideStore's page gives you. It stays on the phone and lets it sign its own apps.")
                step(3, "Install Reze in SideStore", "Add the file from Downloads, or use Install with SideStore here after an update.")
                step(4, "Refresh before 7 days pass", "On Wi-Fi, with the connection on, tap Refresh All in SideStore. No computer is needed. Reze can remind you: turn on Remind me to refresh in Settings › About.")
            } footer: { Text("A free Apple Account keeps three such apps on a device, SideStore included. Your notes stay when an app is refreshed or updated.") }
            Section { Link(destination: URL(string: "https://docs.sidestore.io/docs/installation/prerequisites")!) { Glyph("SideStore's guide", "book") } }
        }.navigationTitle("Install and refresh").navigationBarTitleDisplayMode(.inline)
    }
    private func step(_ number: Int, _ name: LocalizedStringKey, _ words: LocalizedStringKey) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Text(number, format: .number).font(.headline).foregroundStyle(.tint).frame(width: 32, height: 32).background(.tint.opacity(0.14), in: .circle)
            VStack(alignment: .leading, spacing: 3) { Text(name).font(.headline); Text(words).font(.subheadline).foregroundStyle(.secondary) }
        }.padding(.vertical, 5).accessibilityElement(children: .combine)
    }
}
