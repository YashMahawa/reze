import Foundation

extension Notification.Name {
    /// A web picture has come, or cannot: rows waiting for one are laid out again.
    static let webPicture = Notification.Name("reze.webPicture")
}

/// Pictures notes link from the web, kept by the shared core's cache. Reze only
/// asks for one when a note shows it and Settings allows it.
enum WebPictures {
    static let folder: String = {
        let dir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appending(path: "web-images")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.path
    }()
    /// Counts the pictures that came, so what waited for them is laid out again.
    private(set) static var turn = 0
    static var enabled: Bool { UserDefaults.standard.object(forKey: "webImages") as? Bool ?? true }
    private static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 20
        c.httpCookieStorage = nil
        c.httpAdditionalHeaders = ["Accept": "image/*"]
        return URLSession(configuration: c)
    }()

    /// True once a web picture could not be had.
    static func failed(_ target: String) -> Bool { (Core.json("webImage", ["dir": folder, "target": target, "enabled": enabled]) as? [String: Any])?["state"] as? String == "failed" }
    static func asset(_ target: String) -> Asset? {
        guard let state = Core.json("webImage", ["dir": folder, "target": target, "enabled": enabled]) as? [String: Any], let url = state["url"] as? String else { return nil }
        if state["state"] as? String == "start" { download(url) }
        guard state["state"] as? String == "cached", let path = state["path"] as? String else { return nil }
        let file = URL(filePath: path)
        return Asset(url: file, data: { try? Data(contentsOf: file, options: .mappedIfSafe) }, isSvg: path.hasSuffix(".svg"), key: path)
    }

    /// Off the main thread: waits until the web pictures among `targets` are here, up to 20 seconds each, as an export needs them.
    static func fetch(_ targets: [String]) {
        guard enabled else { return }
        for target in Set(targets) {
            for _ in 0..<80 {
                guard let state = Core.json("webImage", ["dir": folder, "target": target, "enabled": true]) as? [String: Any], let url = state["url"] as? String else { break }
                let now = state["state"] as? String
                if now == "start" { download(url) } else if now != "pending" { break }
                Thread.sleep(forTimeInterval: 0.25)
            }
        }
    }

    private static func download(_ url: String) {
        func finish(_ data: Data?) {
            _ = Core.json("webImageFinish", ["dir": folder, "url": url], blob: data)
            DispatchQueue.main.async { turn += 1; NotificationCenter.default.post(name: .webPicture, object: url) }
        }
        guard let address = URL(string: url) else { return finish(nil) }
        session.dataTask(with: address) { data, response, _ in
            let good = (response as? HTTPURLResponse).map { 200..<300 ~= $0.statusCode } ?? false
            finish(good && data?.count ?? 0 <= 25_000_000 ? data : nil)
        }.resume()
    }
}
