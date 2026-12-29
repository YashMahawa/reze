import CryptoKit
import Foundation
import Security

/// This device's place on the user's own relay (`agent-relay/worker`), kept in the Keychain.
struct Pairing: Codable, Equatable {
    var origin: String, group: String, device: String, key: String, connector: String, owner: Bool
    /// The link an AI client is given. Anyone holding it can use the shared notes.
    var link: String { "\(origin)/mcp/\(group)/\(connector)" }

    private static let query: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "dev.agichaos.reze.relay", kSecAttrAccount: "device"]
    static func kept() -> Pairing? {
        var out: CFTypeRef?
        guard SecItemCopyMatching(query.merging([kSecReturnData: true]) { $1 } as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return try? JSONDecoder().decode(Pairing.self, from: data)
    }
    func keep() throws {
        Self.forget()
        let item: [CFString: Any] = [kSecValueData: try JSONEncoder().encode(self), kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly]
        guard SecItemAdd(Self.query.merging(item) { $1 } as CFDictionary, nil) == errSecSuccess else { throw Core.Failure(message: String(localized: "The pairing could not be kept in the Keychain")) }
    }
    static func forget() { SecItemDelete(query as CFDictionary) }

    /// `https://host[:port]` and nothing else.
    static func origin(_ text: String?) -> String? {
        guard let parts = URLComponents(string: (text ?? "").trimmingCharacters(in: CharacterSet(charactersIn: " \n/"))), parts.scheme == "https", let host = parts.host?.lowercased(),
              host.wholeMatch(of: /[a-z0-9.-]+/) != nil, parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil, parts.path.isEmpty else { return nil }
        return "https://\(host)" + (parts.port.map { $0 == 443 ? "" : ":\($0)" } ?? "")
    }
}

/// Requests to the relay, and the one socket it asks this device through. Redirects are never followed.
final class Relay: NSObject, URLSessionTaskDelegate {
    enum State { case off, connecting, on, old }
    typealias Answer = ([String: Any]) async throws -> [String: Any]

    static func secret(_ value: Any?) -> String? { (value as? String).flatMap { $0.wholeMatch(of: /[0-9a-f]{64}/) == nil ? nil : $0 } }
    static func hash(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }

    private lazy var session: URLSession = {
        let setup = URLSessionConfiguration.ephemeral
        setup.timeoutIntervalForRequest = 15
        return URLSession(configuration: setup, delegate: self, delegateQueue: nil)
    }()
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest) async -> URLRequest? { nil }

    func post(_ origin: String, _ path: String, _ body: [String: Any] = [:], bearer: String? = nil) async throws -> [String: Any] {
        guard Pairing.origin(origin) == origin, let url = URL(string: "\(origin)/v2/\(path)") else { throw URLError(.badURL) }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let bearer { request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization") }
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await session.data(for: request)
        guard (response as? HTTPURLResponse)?.statusCode == 200, data.count <= 8192, let reply = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { throw URLError(.badServerResponse) }
        return reply
    }

    /// Pairs with a setup or pairing file.
    func pair(_ file: [String: Any]) async throws -> Pairing {
        guard let origin = Pairing.origin(file["serverOrigin"] as? String), file["version"] as? Int == 2 else { throw URLError(.badURL) }
        var body: [String: Any] = ["platform": "ios"]
        let reply: [String: Any]
        if file["format"] as? String == "reze-owner-setup" {
            guard let code = Self.secret(file["code"]) else { throw URLError(.badURL) }
            reply = try await post(origin, "create", body, bearer: code)
        } else {
            guard file["format"] as? String == "reze-agent-pairing", let group = file["groupId"] as? String, group.wholeMatch(of: /[0-9a-f]{32}/) != nil, let invite = Self.secret(file["invite"]) else { throw URLError(.badURL) }
            body["invite"] = invite
            reply = try await post(origin, "\(group)/join", body)
        }
        guard let group = reply["groupId"] as? String, group.wholeMatch(of: /[0-9a-f]{32}/) != nil, let device = (reply["deviceId"] as? String).flatMap(UUID.init(uuidString:)),
              let key = Self.secret(reply["deviceKey"]), let connector = Self.secret(reply["connectorKey"]), let owner = reply["owner"] as? Bool else { throw URLError(.badServerResponse) }
        return Pairing(origin: origin, group: group, device: device.uuidString.lowercased(), key: key, connector: connector, owner: owner)
    }

    // MARK: The socket

    private var running: Task<Void, Never>?
    func stop() { running?.cancel(); running = nil }

    /// Stays connected until stopped, waiting longer after each failure.
    func start(_ pairing: Pairing, state: @escaping @MainActor (State) -> Void, answer: @escaping Answer) {
        stop()
        running = Task { [session] in
            var failures = 0
            while !Task.isCancelled {
                await state(.connecting)
                var request = URLRequest(url: URL(string: "\(pairing.origin.replacingOccurrences(of: "https://", with: "wss://"))/device?groupId=\(pairing.group)&deviceId=\(pairing.device)")!)
                for (name, value) in ["Authorization": "Bearer \(pairing.key)", "X-Reze-Connector-Hash": Self.hash(Data(pairing.connector.utf8)), "X-Reze-Display-Name": "Reze iOS",
                                      "X-Reze-Platform": "ios", "X-Reze-Preview-Formats": "png,jpeg", "X-Reze-Tools": "3"] { request.setValue(value, forHTTPHeaderField: name) }
                let socket = session.webSocketTask(with: request)
                socket.maximumMessageSize = Self.most
                socket.resume()
                let end = await withTaskCancellationHandler { await Self.listen(socket, pairing, { failures = 0; await state(.on) }, answer) } onCancel: { socket.cancel(with: .normalClosure, reason: nil) }
                socket.cancel(with: .goingAway, reason: nil)
                if Task.isCancelled { return }
                if end == .old { await state(.old); return }
                await state(.off)
                let wait = min(60, pow(2, Double(min(failures, 6)))) * Double.random(in: 0.75...1.25)
                failures += 1
                try? await Task.sleep(for: .seconds(wait))
            }
        }
    }

    private static let most = 5 * 1024 * 1024
    private enum End { case lost, old }
    /// Requests being answered on one connection.
    private actor Busy {
        private var ids: Set<String> = []
        func take(_ id: String) -> Bool { ids.count < 8 && ids.insert(id).inserted }
        func done(_ id: String) { ids.remove(id) }
    }

    private static func listen(_ socket: URLSessionWebSocketTask, _ pairing: Pairing, _ joined: @escaping () async -> Void, _ answer: @escaping Answer) async -> End {
        let busy = Busy()
        var ready = false
        return await withTaskGroup(of: Void.self) { group in
            defer { group.cancelAll() }
            while !Task.isCancelled {
                guard case .string(let text)? = try? await socket.receive(), text.utf8.count <= most, let frame = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else { return .lost }
                switch frame["type"] as? String {
                case "registered":
                    guard frame["groupId"] as? String == pairing.group, frame["deviceId"] as? String == pairing.device else { return .lost }
                    guard frame["protocol"] as? Int == 3 else { return .old }
                    ready = true
                    await joined()
                case "request":
                    guard ready, let id = frame["requestId"] as? String, id.wholeMatch(of: /[a-zA-Z0-9_-]{1,96}/) != nil, await busy.take(id) else { return .lost }
                    if let to = frame["deviceId"] as? String, !to.isEmpty, to != pairing.device { return .lost }
                    group.addTask {
                        var reply: [String: Any] = ["type": "reply", "requestId": id]
                        do { reply["result"] = try await answer(frame) } catch { reply["error"] = "Request rejected" }
                        await busy.done(id)
                        guard !Task.isCancelled, var data = try? JSONSerialization.data(withJSONObject: reply) else { return }
                        if data.count > most { data = Data(#"{"type":"reply","requestId":"\#(id)","error":"Reply too large"}"#.utf8) }
                        try? await socket.send(.string(String(decoding: data, as: UTF8.self)))
                    }
                default: return .lost
                }
            }
            return .lost
        }
    }
}
