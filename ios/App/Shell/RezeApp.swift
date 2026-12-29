import SwiftUI

@main
struct RezeApp: App {
    init() { Core.start() }
    var body: some Scene { WindowGroup { Trial() } }
}

/// Until the app's own screens are here: the welcome note, or the file named by `-note`.
struct Trial: View {
    @Environment(\.colorScheme) private var scheme
    var body: some View { TrialPage(dark: scheme == .dark).ignoresSafeArea() }
}

struct TrialPage: UIViewRepresentable {
    let dark: Bool
    func makeUIView(context: Context) -> ReadPage { let p = ReadPage(); p.insets = UIEdgeInsets(top: 62, left: 0, bottom: 34, right: 0); p.onTick = { _ in }; return p }
    func updateUIView(_ page: ReadPage, context: Context) {
        let args = ProcessInfo.processInfo.arguments
        let folder = Bundle.main.url(forResource: "welcome", withExtension: nil)!
        let file = args.firstIndex(of: "-note").map { URL(filePath: args[$0 + 1]) } ?? folder.appending(path: "Welcome.md")
        let theme = Bundle.main.url(forResource: "red", withExtension: "json", subdirectory: "palettes").flatMap { try? Data(contentsOf: $0) }
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        var style = ReadStyle(palette: Palette(theme: theme, accent: "red", mode: dark ? .dark : .light))
        style.display = UIScreen.main.scale
        style.asset = { target in
            let url = file.deletingLastPathComponent().appending(path: target.removingPercentEncoding ?? target)
            guard FileManager.default.fileExists(atPath: url.path) else { return nil }
            return Asset(url: url, data: { try? Data(contentsOf: url) }, isSvg: url.pathExtension.lowercased() == "svg", key: url.path)
        }
        let start = Date()
        page.onReady = { print("ready", Date().timeIntervalSince(start)) }
        let place = args.firstIndex(of: "-at").flatMap { Int(args[$0 + 1]) }
        page.show((try? String(contentsOf: file, encoding: .utf8)) ?? "", style: style, widthPercent: 90, at: place, folds: [:])
        page.superview?.backgroundColor = style.palette.surface.ui
        page.scroll.backgroundColor = style.palette.surface.ui
    }
}
