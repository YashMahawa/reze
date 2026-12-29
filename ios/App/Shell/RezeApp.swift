import SwiftUI

@main
struct RezeApp: App {
    @Environment(\.scenePhase) private var phase
    init() { Core.start() }
    var body: some Scene {
        WindowGroup {
            Home()
                .tint(AppSettings.shared.tint)
                .preferredColorScheme(AppSettings.shared.scheme)
                .onOpenURL { url in Router.shared.open(Library.shared.openNote(url)) }
        }
        .onChange(of: phase) { _, now in
            let library = Library.shared
            // The relay's socket lives only while Reze is on screen.
            if now == .active { Agent.shared.connect(); Updates.shared.appeared() } else if now == .background { Agent.shared.pause() }
            if now == .active { library.refresh(); library.open.forEach { $0.refresh() } } else { library.open.forEach { $0.settle(); library.remember($0) } }
        }
    }
}

/// Which tab shows, and the notes open over each.
@Observable
final class Router {
    static let shared = Router()
    enum Place: Hashable { case files, recent, settings, search }
    var tab = Place.files
    var paths: [Place: [Shown]] = [:]
    /// The note beside the sidebar on iPad.
    var beside: NoteDocument?
    @ObservationIgnored var wide = false

    /// A note on a tab's stack.
    struct Shown: Hashable {
        let note: NoteDocument
        static func == (a: Shown, b: Shown) -> Bool { a.note === b.note }
        func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(note)) }
    }

    /// The window became wide or narrow: the note on screen stays on screen.
    func fit(wide now: Bool) {
        guard now != wide else { return }
        let note = current
        wide = now
        guard let note else { return }
        if now { beside = note } else {
            if tab == .settings { tab = .files }
            paths[tab] = [Shown(note: note)]
        }
    }

    /// The note on screen.
    var current: NoteDocument? { wide ? beside : paths[tab]?.last?.note }

    func open(_ note: NoteDocument?) {
        guard let note else { return }
        if wide { beside = note; return }
        let tab = tab == .settings ? .files : tab
        self.tab = tab
        if paths[tab]?.last?.note !== note { paths[tab, default: []].append(Shown(note: note)) }
    }
    /// Another open note takes this one's place.
    func swap(_ note: NoteDocument) {
        if wide { beside = note } else if paths[tab]?.isEmpty == false { paths[tab]![paths[tab]!.count - 1] = Shown(note: note) }
    }
    /// The note on screen was closed.
    func closed() { if wide { beside = Library.shared.open.first } else if paths[tab]?.isEmpty == false { paths[tab]!.removeLast() } }
    func path(_ place: Place) -> Binding<[Shown]> { Binding { self.paths[place] ?? [] } set: { self.paths[place] = $0 } }
}

struct Home: View {
    @Environment(\.horizontalSizeClass) private var width
    @State private var router = Router.shared
    @State private var library = Library.shared
    @State private var started = false

    var body: some View {
        Group {
            if width == .regular { WideHome() } else {
                TabView(selection: $router.tab) {
                    Tab("Files", systemImage: "folder", value: .files) { stack(.files) { FilesView() } }
                    Tab("Recent", systemImage: "clock", value: .recent) { stack(.recent) { RecentView() } }
                    Tab("Settings", systemImage: "gearshape", value: .settings) { NavigationStack { SettingsView() } }
                    Tab(value: .search, role: .search) { stack(.search) { SearchView() } }
                }
                .tabBarMinimizeBehavior(.onScrollDown)
                .tabViewSearchActivation(.searchTabSelection)
            }
        }
        .onChange(of: width, initial: true) { _, now in router.fit(wide: now == .regular) }
        .task {
            guard !started else { return }
            started = true
            Launch.run()
        }
        .alert("Reze", isPresented: Binding { library.message != nil } set: { if !$0 { library.message = nil } }) { Button("OK") {} } message: { Text(library.message ?? "") }
    }

    private func stack<Root: View>(_ place: Router.Place, @ViewBuilder _ root: () -> Root) -> some View {
        NavigationStack(path: router.path(place)) {
            root().navigationDestination(for: Router.Shown.self) { NoteView(note: $0.note).id(ObjectIdentifier($0.note)).toolbar(.hidden, for: .tabBar) }
        }
    }
}

/// iPad: files at the side, the note beside them.
struct WideHome: View {
    @State private var router = Router.shared
    @State private var sheet: Sheet?
    @State private var column = NavigationSplitViewVisibility.automatic
    enum Sheet: String, Identifiable { case search, recent, settings; var id: String { rawValue } }

    var body: some View {
        NavigationSplitView(columnVisibility: $column) {
            FilesView(top: {
                Section {
                    row("Search", "magnifyingglass", .search)
                    row("Recent", "clock", .recent)
                    row("Settings", "gearshape", .settings)
                }
            })
        } detail: {
            if let note = router.beside { NoteView(note: note).id(ObjectIdentifier(note)) } else {
                ContentUnavailableView("Open a note", systemImage: "doc.text").frame(maxWidth: .infinity, maxHeight: .infinity).background(AppSettings.shared.surface.ignoresSafeArea())
            }
        }
        .sheet(item: $sheet) { which in
            NavigationStack {
                Group {
                    switch which {
                    case .search: SearchView()
                    case .recent: RecentView()
                    case .settings: SettingsView()
                    }
                }
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { sheet = nil } } }
            }
        }
        .onChange(of: router.beside?.id) { sheet = nil }
    }
    private func row(_ name: LocalizedStringKey, _ icon: String, _ to: Sheet) -> some View {
        Button { sheet = to } label: { Label { Text(name).foregroundStyle(.primary) } icon: { Image(systemName: icon).foregroundStyle(.tint) } }
    }
}

/// How the app starts: the last note again, or what a test asked for.
enum Launch {
    @MainActor static func run() {
        let args = ProcessInfo.processInfo.arguments, router = Router.shared, library = Library.shared
        func value(_ name: String) -> String? { args.firstIndex(of: name).flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil } }
        #if DEBUG
        if args.contains("-landscape") {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                for case let scene as UIWindowScene in UIApplication.shared.connectedScenes { scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscapeRight)) }
            }
        }
        if let file = value("-pair"), let made = (try? Data(contentsOf: URL(filePath: file))).flatMap({ try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }) {
            Task { @MainActor in do { if Agent.shared.pairing != nil { _ = await Agent.shared.leave() }; try await Agent.shared.pair(made); Agent.shared.sharing = true } catch { Library.shared.message = "pair: \(error)" } }
        }
        if let file = value("-link") { try? Agent.shared.pairing?.link.write(toFile: file, atomically: true, encoding: .utf8) }
        if let tab = value("-tab") { router.tab = ["recent": .recent, "settings": .settings, "search": .search][tab] ?? .files; return }
        if let id = value("-customTheme") { AppSettings.shared.customTheme = id == "none" ? "" : id }
        if let path = value("-note") {
            let note = library.openNote(URL(filePath: path), place: value("-at").flatMap { Int($0) })
            if let mode = value("-mode") { note?.mode = mode }
            return router.open(note)
        }
        if args.contains("-files") { return }
        #endif
        guard router.beside == nil, router.paths.values.allSatisfy(\.isEmpty) else { return }
        if library.recents.isEmpty { router.open(library.openNote(URL.documentsDirectory.appending(path: "Welcome.reze"))) }
        else if AppSettings.shared.startup == "restore", let last = library.recents.max(by: { $0.opened < $1.opened }), let url = Library.resolve(last.bookmark), FileManager.default.fileExists(atPath: url.path) { router.open(library.openNote(url)) }
        else if AppSettings.shared.startup == "new" { router.open(library.newNote(portable: false)) }
    }
}
