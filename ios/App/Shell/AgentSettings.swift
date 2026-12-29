import CoreImage.CIFilterBuiltins
import SwiftUI
import UniformTypeIdentifiers
import VisionKit

/// Settings › Agent connection: an AI client reaches the notes open here through the user's own relay.
struct AgentSettings: View {
    @State private var agent = Agent.shared
    @State private var busy = false
    @State private var importing = false
    @State private var scanning = false
    @State private var pending: Pending?
    @State private var devices: [Device] = []
    @State private var invite: Invite?
    @State private var removing: Device?
    @State private var leaving = false
    @State private var message: String?
    @State private var shared: ExportSheet.Made?
    private static var canScan: Bool {
        #if DEBUG && targetEnvironment(simulator)
        true
        #else
        DataScannerViewController.isSupported
        #endif
    }
    struct Pending: Identifiable { let file: [String: Any], origin: String; var id: String { origin }; var owner: Bool { file["format"] as? String == "reze-owner-setup" } }
    struct Device: Identifiable { let id: String, platform: String, online: Bool }
    struct Invite: Identifiable { let words: String; var id: String { words } }

    var body: some View {
        ThemedForm {
            if let pairing = agent.pairing { paired(pairing) } else {
                Section {
                    Button { importing = true } label: { Glyph("Open setup or pairing file…", "doc") }
                    if Self.canScan { Button { scanning = true } label: { Glyph("Scan pairing code", "qrcode.viewfinder") } }
                } header: { Text("Connect your device") } footer: {
                    Text("Reach the notes open here from claude.ai, ChatGPT or an agent on another computer, through a relay server of your own. On your first device, open Reze-setup.json within 15 minutes of setting up your server. For another device, choose Add device on your first one, then scan its code or open the pairing file.")
                }
            }
            Section {
                Button { guide() } label: { Glyph("Share agent guide…", "book") }
                if let skill = Bundle.main.url(forResource: "reze-skill", withExtension: "zip") { Button { shared = .init(url: skill) } label: { Glyph("Share Reze skill…", "shippingbox") } }
            } footer: { Text("They teach an agent to write and edit Reze notes. They hold no keys.") }
        }
        .disabled(busy)
        .overlay { if busy { ProgressView() } }
        .task(id: agent.pairing) { await refresh() }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json, .plainText]) { result in
            guard let url = try? result.get() else { return }
            let reached = url.startAccessingSecurityScopedResource()
            defer { if reached { url.stopAccessingSecurityScopedResource() } }
            take((try? Data(contentsOf: url)) ?? Data())
        }
        .sheet(isPresented: $scanning) { ScanSheet { scanning = false; take(Data($0.utf8)) } }
        .sheet(item: $shared) { ShareSheet(url: $0.url) }
        .sheet(item: $invite) { InviteSheet(words: $0.words) }
        .alert(pending?.owner == true ? "Set up sharing?" : "Join devices?", isPresented: Binding { pending != nil } set: { if !$0 { pending = nil } }, presenting: pending) { found in
            Button(found.owner ? "Set up" : "Join") { run { try await agent.pair(found.file) } }
            Button("Cancel", role: .cancel) {}
        } message: { Text("\($0.origin)\n\nOnly trust a server you control. It can read and change shared notes.") }
        .alert("Reze", isPresented: Binding { message != nil } set: { if !$0 { message = nil } }) { Button("OK") {} } message: { Text(message ?? "") }
    }

    @ViewBuilder private func paired(_ pairing: Pairing) -> some View {
        Section {
            Toggle(isOn: $agent.sharing) { Text("Share tabs and workspace folder"); Text(status) }
            Button {
                UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: pairing.link]], options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(600)])
                message = String(localized: "AI link copied. It leaves the clipboard after 10 minutes.")
            } label: { Glyph("Copy AI link", "link") }
        } header: { Text(verbatim: pairing.origin) } footer: {
            Text("Anyone with the AI link can search, open, create, edit and export notes in the current folder and access open tabs. It works while Reze is on screen; iOS pauses it in the background.")
        }
        Section {
            LabeledContent("This device", value: String(pairing.device.prefix(8)))
            ForEach(devices) { device in
                LabeledContent { if pairing.owner { Button("Remove", role: .destructive) { removing = device }.buttonStyle(.borderless) } } label: {
                    Text("\(device.platform == "android" ? "Android" : device.platform == "ios" ? "iPhone or iPad" : String(localized: "Computer")) · \(String(device.id.prefix(8)))")
                    Text(device.online ? "Online" : "Offline")
                }
            }
            if pairing.owner { Button { add(pairing) } label: { Glyph("Add device…", "plus") } }
            Button { run { try await load(pairing) } } label: { Glyph("Refresh devices", "arrow.clockwise") }
        } header: { Text("Devices") } footer: { if !pairing.owner { Text("Only the device that set up sharing can add another. Choose Add device on that one.") } }
        .confirmationDialog("Remove this device?", isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } }, titleVisibility: .visible, presenting: removing) { device in
            Button("Remove", role: .destructive) { run { _ = try await agent.relay.post(pairing.origin, "\(pairing.group)/remove", ["deviceId": device.id], bearer: pairing.key); try await load(pairing) } }
        }
        Section {
            Button(pairing.owner ? "Remove all devices" : "Remove this device", role: .destructive) { leaving = true }
        }
        .confirmationDialog(pairing.owner ? "Remove all devices?" : "Remove this device?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Remove", role: .destructive) {
                run { if !(await agent.leave()) { message = String(localized: "This device's keys were erased, but the relay could not confirm the removal.") } }
            }
        } message: { if pairing.owner { Text("The AI link stops working, and every device has to be paired again.") } }
    }
    private var status: String {
        guard agent.sharing else { return String(localized: "Off") }
        switch agent.state {
        case .on: return String(localized: "Connected")
        case .connecting: return String(localized: "Connecting")
        case .old: return String(localized: "Update your relay Worker and reconnect.")
        case .off: return String(localized: "Disconnected")
        }
    }
    private func run(_ work: @escaping () async throws -> Void) {
        busy = true
        Task { do { try await work() } catch { message = String(localized: "Could not connect. Check your server or use a fresh setup or pairing file.") }; busy = false }
    }
    private func take(_ data: Data) {
        guard data.count <= 8192, let file = try? JSONSerialization.jsonObject(with: data) as? [String: Any], file["version"] as? Int == 2, let origin = Pairing.origin(file["serverOrigin"] as? String) else { message = String(localized: "Invalid pairing file."); return }
        // The picker or scanner leaves before the question comes.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { pending = Pending(file: file, origin: origin) }
    }
    private func refresh() async { if let pairing = agent.pairing { try? await load(pairing) } else { devices = [] } }
    private func load(_ pairing: Pairing) async throws {
        let rows = try await agent.relay.post(pairing.origin, "\(pairing.group)/devices", bearer: pairing.key)["devices"] as? [[String: Any]] ?? []
        devices = rows.compactMap { row in (row["deviceId"] as? String).map { Device(id: $0, platform: row["platform"] as? String ?? "", online: row["connected"] as? Bool ?? false) } }.filter { $0.id != pairing.device }
    }
    private func add(_ pairing: Pairing) {
        run {
            guard let code = Relay.secret(try await agent.relay.post(pairing.origin, "\(pairing.group)/invite", bearer: pairing.key)["invite"]) else { throw URLError(.badServerResponse) }
            let file: [String: Any] = ["format": "reze-agent-pairing", "version": 2, "serverOrigin": pairing.origin, "groupId": pairing.group, "invite": code]
            invite = Invite(words: String(decoding: try JSONSerialization.data(withJSONObject: file, options: [.sortedKeys, .withoutEscapingSlashes]), as: UTF8.self))
        }
    }
    private func guide() {
        let skill = Bundle.main.url(forResource: "reze-agent-SKILL", withExtension: "md").flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
        let words = skill + """


        # Connection for this device

        Keep Reze on screen with sharing on while the agent uses the notes. Reze pauses in the background.
        The AI link is a secret and is not in this guide. In Reze, open Settings, then Agent connection, and tap Copy AI link. It is a Streamable HTTP MCP address.
        If several paired devices are online, call list_devices first and pass a deviceId.
        Edits need the SHA-256 revision that read_tab returned. After a revision conflict, read the tab again and rebuild the edit.
        The relay passes requests on and does not store notes.

        """
        let url = URL.temporaryDirectory.appending(path: "Reze-agent-guide.md")
        if (try? Data(words.utf8).write(to: url)) != nil { shared = .init(url: url) }
    }
}

/// A code for one more device, good once and for five minutes.
private struct InviteSheet: View {
    let words: String
    @Environment(\.dismiss) private var dismiss
    @State private var shared: ExportSheet.Made?
    var body: some View {
        NavigationStack {
            VStack(spacing: 18) {
                if let code { Image(uiImage: code).interpolation(.none).resizable().scaledToFit().frame(maxWidth: 260).padding(14).background(.white, in: .rect(cornerRadius: 20)).accessibilityLabel("Pairing code") }
                Text("Use once within five minutes. Keep this code private.").font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
                Button("Share pairing file…", systemImage: "square.and.arrow.up") {
                    let url = URL.temporaryDirectory.appending(path: "Reze-pairing.json")
                    if (try? Data(words.utf8).write(to: url, options: .completeFileProtection)) != nil { shared = .init(url: url) }
                }.buttonStyle(.glass)
            }
            .padding(24)
            .navigationTitle("Add device").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } } }
            .sheet(item: $shared) { ShareSheet(url: $0.url) }
        }
        .presentationDetents([.medium, .large])
        .task { try? await Task.sleep(for: .seconds(300)); if !Task.isCancelled { dismiss() } }
        .onDisappear { try? FileManager.default.removeItem(at: .temporaryDirectory.appending(path: "Reze-pairing.json")) }
    }
    private var code: UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(words.utf8)
        return filter.outputImage.flatMap { CIContext().createCGImage($0, from: $0.extent) }.map { UIImage(cgImage: $0) }
    }
}

/// The camera with a frame to hold the code in.
private struct ScanSheet: View {
    let found: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        ZStack {
            #if DEBUG && targetEnvironment(simulator)
            LentCamera(found: found)
            #else
            Scanner(found: found)
            #endif
            RoundedRectangle(cornerRadius: 34, style: .continuous).strokeBorder(.white.opacity(0.9), lineWidth: 3).frame(width: 250, height: 250).shadow(radius: 8).allowsHitTesting(false)
            VStack {
                HStack { Spacer(); Button("Close", systemImage: "xmark") { dismiss() }.labelStyle(.iconOnly).font(.headline).frame(width: 44, height: 44).glassEffect(.regular.interactive(), in: .circle) }.padding(16)
                Spacer()
                Text("Fit the QR code from your other device inside the frame.").font(.subheadline.weight(.medium)).multilineTextAlignment(.center)
                    .padding(.horizontal, 20).padding(.vertical, 13).glassEffect().padding(.horizontal, 24).padding(.bottom, 36)
            }
        }.background(.black).ignoresSafeArea(edges: .bottom)
    }
}

#if DEBUG && targetEnvironment(simulator)
/// The simulator has no camera. The phone viewer lends its own through the Mac.
private struct LentCamera: View {
    let found: (String) -> Void
    @State private var frame: UIImage?
    var body: some View {
        GeometryReader { room in
            if let frame { Image(uiImage: frame).resizable().scaledToFill().frame(width: room.size.width, height: room.size.height).clipped() } else { ProgressView("Waiting for the phone's camera").tint(.white).foregroundStyle(.white).frame(maxWidth: .infinity, maxHeight: .infinity) }
        }.task {
            let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
            while !Task.isCancelled {
                if let (data, _) = try? await URLSession.shared.data(from: URL(string: "http://127.0.0.1:3217/camera/frame")!), let image = UIImage(data: data), let still = CIImage(data: data) {
                    frame = image
                    if let words = (detector?.features(in: still) as? [CIQRCodeFeature])?.compactMap(\.messageString).first { return found(words) }
                }
                try? await Task.sleep(for: .milliseconds(70))
            }
        }
    }
}
#endif

/// The system's camera scanner, for a pairing code.
private struct Scanner: UIViewControllerRepresentable {
    let found: (String) -> Void
    final class Keeper: NSObject, DataScannerViewControllerDelegate {
        var found: ((String) -> Void)?
        func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            for case .barcode(let code) in items { if let words = code.payloadStringValue, let found { self.found = nil; scanner.stopScanning(); found(words) } }
        }
    }
    func makeCoordinator() -> Keeper { let keeper = Keeper(); keeper.found = found; return keeper }
    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        DispatchQueue.main.async { try? scanner.startScanning() }
        return scanner
    }
    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}
}
