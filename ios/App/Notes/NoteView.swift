import SwiftUI

/// One note: read, or written as Source, with glass bars that step aside.
struct NoteView: View {
    @Environment(Router.self) private var router
    @Environment(\.openWindow) private var openWindow
    @Environment(\.supportsMultipleWindows) private var windows
    @Bindable var note: NoteDocument
    @State private var settings = AppSettings.shared
    @State private var library = Library.shared
    @State private var page: ReadPage?
    @State private var bars = Bars()
    @State private var writer = Writer()
    @State private var fullscreen = false
    @State private var contents = false
    @State private var exporting = false
    @State private var renaming = false
    @State private var name = ""
    @State private var toast: String?
    @State private var closing = false
    @State private var top: CGFloat = 0
    @State private var finder = Finder()
    @State private var tool: NoteSheets.Tool?
    /// Whether two panes fit, and the mode Split was entered from.
    @State private var splitRoom = false
    @State private var before = "live"
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL

    /// Full screen shows its controls for a while after a tap or a swipe from the top.
    @State private var revealed = false
    @State private var reveals = 0
    @State private var menuOpen = false
    /// Changes with every step of a scroll, so it must not be state the view is made again for.
    private final class Travel { var gone: CGFloat = 0 }
    @State private var travel = Travel()
    private var mode: String { note.mode == "split" && !splitRoom ? before : note.mode }
    private var modes: [String] { splitRoom ? ["live", "editor", "reader", "split"] : ["live", "editor", "reader"] }
    /// The note's width, and whether iPad shows it in a window with its own buttons at the corner.
    @State private var width: CGFloat = 0
    @State private var windowed = false
    /// The status bar's height, without the note's own bar.
    @State private var clock: CGFloat = 0
    /// iPad keeps the switch and the tools in the top bar while they fit beside the name; else they sit at the bottom as on iPhone.
    private var barOnTop: Bool { sizeClass == .regular && width >= (windowed ? 900 : 800) && UIDevice.current.userInterfaceIdiom == .pad }

    var body: some View {
        let palette = settings.palette(settings.mode(dark: scheme == .dark, fullscreen: fullscreen))
        GeometryReader { room in
            let insets = UIEdgeInsets(top: max(top, room.safeAreaInsets.top), left: 0, bottom: room.safeAreaInsets.bottom + (finder.shown ? FindBar.height(finder, writes: mode != "reader") + 12 : barOnTop ? 16 : 56), right: 0)
            let style = ReadStyle.make(settings, palette, note: note)
            HStack(spacing: 0) {
                if mode != "reader" {
                    EditorView(note: note, style: style, widthPercent: settings.widthPercent, insets: insets, writer: writer,
                               actions: .init(link: follow, message: say, scrolled: scrolled, placed: { if mode == "split" { page?.go(to: $0, animated: false) } }), source: mode != "live")
                }
                if mode == "split" { Rectangle().fill(palette.outlineVariant.swiftUI).frame(width: 1) }
                if mode == "reader" || mode == "split" {
                    ReadPageView(text: note.text, style: style, widthPercent: settings.widthPercent, insets: insets, place: note.place, folds: note.folds, centred: settings.centreLock, setUp: setUp)
                }
            }
            .ignoresSafeArea(edges: .vertical)
            .simultaneousGesture(TapGesture().onEnded { reveal() }, isEnabled: fullscreen)
            .overlay(alignment: .top) {
                if fullscreen, !revealed { Color.clear.frame(height: 32).contentShape(.rect).ignoresSafeArea().gesture(DragGesture(minimumDistance: 8).onChanged { if $0.translation.height > 8 { reveal() } }) }
            }
            .onChange(of: room.safeAreaInsets.top, initial: true) { _, now in top = max(top, now) }
            .onChange(of: room.size.width, initial: true) { _, now in
                top = room.safeAreaInsets.top
                // Two panes where there is room for them, as Android's rule; else back to the one before.
                splitRoom = now >= 600
                width = now
                if let window = (UIApplication.shared.connectedScenes.first { $0.activationState == .foregroundActive } as? UIWindowScene)?.keyWindow { clock = window.safeAreaInsets.top; windowed = window.bounds.size != window.screen.bounds.size }
                if !splitRoom, note.mode == "split" { note.mode = before }
            }
        }
        .background { if let theme = settings.themeDocument { Backdrop(theme: theme, mode: settings.mode(dark: scheme == .dark, fullscreen: fullscreen)) } }
        .background(palette.surface.swiftUI.ignoresSafeArea())
        .overlay { if !fullscreen || revealed { edges(palette.surface) } }
        .overlay(alignment: .bottom) { VStack(spacing: 8) { if !writer.suggestions.isEmpty { SuggestionList(writer: writer).padding(.horizontal, 12) }; bottomBar }.frame(maxWidth: .infinity).padding(.bottom, windowed && !barOnTop ? 10 : 0) }
        .overlay(alignment: .bottom) { if let toast { Text(toast).font(.subheadline.weight(.medium)).padding(.horizontal, 18).padding(.vertical, 11).glassEffect().padding(.bottom, 74).transition(.opacity.combined(with: .move(edge: .bottom))) } }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { bar }
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar(fullscreen && !revealed ? .hidden : .visible, for: .navigationBar)
        .background { BarSlideHost(bars: bars, off: fullscreen) }
        .statusBarHidden(fullscreen)
        .persistentSystemOverlays(fullscreen && !revealed ? .hidden : .automatic)
        .animation(.snappy(duration: 0.28), value: fullscreen && !revealed)
        .onChange(of: fullscreen) { _, now in revealed = false; bars.small = false; if now { say(String(localized: "Tap the page for controls")) } }
        .task(id: reveals) {
            guard reveals > 0 else { return }
            repeat { try? await Task.sleep(for: .seconds(4)) } while !Task.isCancelled && (menuOpen || contents || finder.shown || tool != nil || exporting || renaming)
            if !Task.isCancelled { revealed = false }
        }
        .modifier(NoteSheets(note: note, writer: writer, tool: $tool, edit: edit, say: say))
        .onChange(of: note.mode, initial: true) { was, now in
            if now != "split" { before = now }
            bars.small = false
            finder.reading = now == "reader"
            DispatchQueue.main.async { finder.keeper = writer.keeper; finder.look() }
        }
        .onChange(of: note.text) { if finder.shown { finder.look() } }
        .background { Group {
            Button("") { finder.open() }.keyboardShortcut("f")
            Button("") { finder.replacing = true; finder.open() }.keyboardShortcut("f", modifiers: [.command, .option])
            Button("") { finder.step(1) }.keyboardShortcut("g")
            Button("") { finder.step(-1) }.keyboardShortcut("g", modifiers: [.command, .shift])
            Button("") { note.save(); say(String(localized: "Saved")) }.keyboardShortcut("s")
            Button("") { tool = .saveAs }.keyboardShortcut("s", modifiers: [.command, .shift])
            Button("") { exporting = true }.keyboardShortcut("e", modifiers: [.command, .shift])
            Button("") { fullscreen.toggle() }.keyboardShortcut("f", modifiers: [.command, .control])
            Button("") { if note.dirty, !settings.autosave { closing = true } else { close() } }.keyboardShortcut("w")
            if fullscreen { Button("") { fullscreen = false }.keyboardShortcut(.cancelAction) }
        }.opacity(0).accessibilityHidden(true) }
        .sheet(isPresented: $contents) { ContentsSheet(note: note) { go(to: $0) } }
        .sheet(isPresented: $exporting) { ExportSheet(note: note) }
        .alert("Rename note", isPresented: $renaming) {
            TextField("Name", text: $name).autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Rename") { library.rename(note.url, to: name) }
        }
        .alert("Save changes to “\(note.name)”?", isPresented: $closing) {
            Button("Save") { note.save(); close() }
            Button("Don't save", role: .destructive) { note.discard(); close() }
            Button("Cancel", role: .cancel) {}
        }
        .alert("Changed on disk", isPresented: .constant(note.conflicted)) {
            Button("Reload from disk", role: .destructive) { note.reload() }
            Button("Keep mine") { note.save(overwriting: true) }
        } message: { Text("This note was changed by another app while you were editing it.") }
        .onChange(of: note.jump, initial: true) { _, to in if let to { note.jump = nil; go(to: to) } }
        #if DEBUG
        .task {
            let arguments = ProcessInfo.processInfo.arguments
            func value(_ name: String) -> String? { arguments.firstIndex(of: name).flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil } }
            try? await Task.sleep(for: .seconds(1.5))
            if let mode = value("-mode"), note.mode != mode { note.mode = mode }
            if let words = value("-find") { finder.query = words; finder.replacing = arguments.contains("-replace"); finder.open() }
            if let which = value("-tool") { tool = ["statistics": .statistics, "repairs": .repairs, "share": .share, "saveas": .saveAs][which] }
        }
        #endif
        #if DEBUG
        .task { if UserDefaults.standard.string(forKey: "export") != nil { exporting = true } }
        #endif
        .onReceive(NotificationCenter.default.publisher(for: .command)) { command in
            guard router === Router.shared, router.current === note, let id = command.object as? String else { return }
            act(id)
        }
        .onDisappear { note.settle(); library.remember(note) }
    }

    // MARK: Bars

    @ToolbarContentBuilder private var bar: some ToolbarContent {
        if barOnTop {
            ToolbarItem(placement: .topBarLeading) { title }.sharedBackgroundVisibility(.hidden)
            ToolbarItem(placement: .principal) { switcher.frame(width: 300).glassEffect(.regular, in: .capsule) }.sharedBackgroundVisibility(.hidden)
        } else { ToolbarItem(placement: .principal) { title } }
        ToolbarItemGroup(placement: .topBarTrailing) {
            if writer.writing {
                Button("Undo", systemImage: "arrow.uturn.backward") { writer.run("undo") }.disabled(!writer.canUndo).tint(.primary)
                Button("Done", systemImage: "keyboard.chevron.compact.down") { writer.view?.resignFirstResponder() }.tint(.primary)
            } else if finder.shown, finder.replacing, mode != "reader" {
                Button("Undo", systemImage: "arrow.uturn.backward") { writer.run("undo"); finder.look() }.disabled(!writer.canUndo).tint(.primary)
            } else {
                Button("Find in note", systemImage: "magnifyingglass") { finder.open() }.tint(.primary)
            }
            if barOnTop {
                Button("Contents", systemImage: "list.bullet") { contents = true }.tint(.primary)
                Button(fullscreen ? "Exit full screen" : "Full screen", systemImage: fullscreen ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right") { fullscreen.toggle() }.tint(.primary)
            }
            if fullscreen, mode != "editor" {
                Button(settings.centreLock ? "Centre locked · unlock horizontal movement" : "Lock document to centre", systemImage: settings.centreLock ? "lock" : "lock.open") {
                    settings.centreLock.toggle(); reveal(); say(settings.centreLock ? String(localized: "Locked to the centre") : String(localized: "Moves sideways when zoomed"))
                }.tint(.primary).contentTransition(.symbolEffect(.replace))
            }
            Menu("More", systemImage: "ellipsis") {
                Section {}.onAppear { menuOpen = true }.onDisappear { menuOpen = false }
                if writer.writing {
                    Button("Redo", systemImage: "arrow.uturn.forward") { writer.run("redo") }.disabled(!writer.canRedo)
                    Button("Find in note", systemImage: "magnifyingglass") { finder.open() }
                    Divider()
                }
                Button("Save", systemImage: "square.and.arrow.down") { note.save(); say(String(localized: "Saved")) }
                Button("Save as", systemImage: "square.and.arrow.down.on.square") { tool = .saveAs }
                Button("Export", systemImage: "square.and.arrow.up") { note.save(); exporting = true }
                Button("Share note", systemImage: "paperplane") { tool = .share }
                Divider()
                Menu("Insert picture", systemImage: "photo") {
                    Button("Photos", systemImage: "photo.on.rectangle") { tool = .picture }
                    Button("Files", systemImage: "folder") { tool = .files }
                }
                Button("Fix LaTeX", systemImage: "wrench.and.screwdriver") { tool = .repairs }
                Button("Word count", systemImage: "textformat.123") { tool = .statistics }
                if !fullscreen { Toggle("Lock to centre", systemImage: "lock", isOn: $settings.centreLock) }
                if mode != "reader" { Button(settings.formatButtons ? "Hide formatting buttons" : "Show formatting buttons", systemImage: "textformat") { settings.formatButtons.toggle() } }
                Divider()
                if windows { Button("Open in new window", systemImage: "macwindow.badge.plus") { note.save(); openWindow(value: note.url) } }
                Button("Rename note", systemImage: "pencil") { name = note.name; renaming = true }
                Button("Reopen closed", systemImage: "clock.arrow.circlepath") { if let last = library.reopen() { router.open(last) } }.disabled(library.closed.isEmpty)
                Button("Close note", systemImage: "xmark") { if note.dirty, !settings.autosave { closing = true } else { close() } }
                Divider()
                Link(destination: URL(string: "https://github.com/YashMahawa/reze/issues/new")!) { Label("Report a bug", systemImage: "ladybug") }
            }.tint(.primary)
        }
    }
    private var title: some View {
        Menu {
            Section("Open notes") {
                ForEach(library.open) { other in
                    Button { router.swap(other) } label: { if other === note { Label(other.name, systemImage: "checkmark") } else { Text(other.name) } }
                }
            }
        } label: {
            HStack(spacing: 5) { Text(note.name).font(.headline).lineLimit(1); Image(systemName: "chevron.down").font(.caption2.weight(.bold)).foregroundStyle(.secondary) }
                .padding(.horizontal, 16).frame(height: 44).frame(maxWidth: barOnTop ? (width < 900 ? 170 : 220) : nil).contentShape(.capsule)
        }
        .buttonStyle(.plain).tint(.primary).glassEffect(.regular.interactive(), in: .capsule)
    }
    private var switcher: some View {
        let palette = settings.palette(settings.mode(dark: scheme == .dark, fullscreen: false))
        return GlassPicker(names: modes.map(modeName), chosen: modes.firstIndex(of: mode) ?? 0, ink: UIColor(settings.tint), fill: palette.dark ? UIColor(settings.tint).withAlphaComponent(0.2) : palette.high.ui.withAlphaComponent(0.85), height: barOnTop ? 44 : 48) { note.mode = modes[$0] }
    }

    @ViewBuilder private var bottomBar: some View {
        if finder.shown {
            FindBar(finder: finder, writes: mode != "reader") { withAnimation(.snappy) { note.mode = "live" } }
        } else if writer.writing, mode != "reader" {
            if settings.formatButtons { GeometryReader { room in FormattingBar(writer: writer).padding(.horizontal, 10).frame(width: mode == "split" ? room.size.width / 2 : room.size.width) }.frame(height: 48).padding(.bottom, 8) }
        } else {
            restingBar
        }
    }
    @ViewBuilder private var restingBar: some View {
        if fullscreen && !revealed || barOnTop {
            EmptyView()
        } else {
            GlassEffectContainer(spacing: 4) {
                HStack(spacing: 10) {
                    round("Contents", "list.bullet") { contents = true }
                    switcher.frame(maxWidth: splitRoom ? 340 : 260).glassEffect(.regular, in: .capsule)
                    round(fullscreen ? "Exit full screen" : "Full screen", fullscreen ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right") { fullscreen.toggle() }
                }
            }.padding(.horizontal, 20)
            // Kept, only moved: making the glass anew costs frames.
            .modifier(SlidesAway(bars: bars, off: fullscreen))
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }
    private func round(_ name: LocalizedStringKey, _ icon: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(width: 48, height: 48).contentShape(.circle) }
            .buttonStyle(.plain).glassEffect(.regular.interactive(), in: .circle).accessibilityLabel(name)
    }
    private func modeName(_ mode: String) -> String { mode == "editor" ? String(localized: "Source") : mode == "live" ? String(localized: "Live") : mode == "split" ? String(localized: "Split") : String(localized: "Read") }

    // MARK: The page

    /// The page fades out under the bars, so the glass and the clock stay readable on any palette.
    private func edges(_ colour: Colour) -> some View {
        GeometryReader { room in
            let page = colour.swiftUI
            VStack(spacing: 0) {
                TopShade(bars: bars, page: page, tall: room.safeAreaInsets.top, clock: clock, fullscreen: fullscreen, revealed: revealed)
                Spacer(minLength: 0)
                if !barOnTop {
                    LinearGradient(colors: [page.opacity(0), page.opacity(0.85)], startPoint: .top, endPoint: .bottom).frame(height: room.safeAreaInsets.bottom + 48)
                }
            }.ignoresSafeArea()
        }.allowsHitTesting(false).accessibilityHidden(true)
    }

    /// A command by name, from the palette.
    private func act(_ id: String) {
        switch id {
        case "find": finder.open()
        case "replace": finder.replacing = true; finder.open()
        case "contents": contents = true
        case "fullscreen": fullscreen.toggle()
        case "export": note.save(); exporting = true
        case "share": tool = .share
        case "saveas": tool = .saveAs
        case "save": note.save(); say(String(localized: "Saved"))
        case "rename": name = note.name; renaming = true
        case "repairs": tool = .repairs
        case "statistics": tool = .statistics
        case "close": if note.dirty, !settings.autosave { closing = true } else { close() }
        case "live", "editor", "reader", "split": if id != "split" || splitRoom { note.mode = id }
        default: writer.run(id)
        }
    }

    private func close() { library.close(note); router.closed() }

    private func setUp(_ page: ReadPage) {
        DispatchQueue.main.async { self.page = page; Agent.shared.page = page; finder.page = page; finder.keeper = writer.keeper; if finder.shown { finder.look() } }
        page.onPlace = { [weak note, weak writer] in
            note?.place = $0
            if note?.mode == "split" { writer?.keeper?.go(to: $0, animated: false) }
        }
        page.onRow = { [weak note, weak writer] in
            guard note?.mode == "split", let keeper = writer?.keeper else { return }
            keeper.go(to: $0, animated: false)
            keeper.view.selectedRange = NSRange(location: min($0, keeper.view.textStorage.length), length: 0)
        }
        page.onFolds = { [weak note] in note?.folds = $0 }
        page.onTick = { [weak note, weak writer] in if note?.mode == "split", let keeper = writer?.keeper { keeper.tick($0) } else { note?.tick($0) } }
        page.onScroll = scrolled
        page.canRun = true
        page.onLink = follow
        page.onPeek = peek
        page.onMessage = { say($0) }
    }
    /// Reading on hides the bars and turning back brings them, each after a steady 24 points, as on Android.
    private func scrolled(_ moved: CGFloat, _ atTop: Bool) {
        if fullscreen { if revealed, abs(moved) > 1 { revealed = false }; return }
        travel.gone = travel.gone * moved < 0 ? moved : travel.gone + moved
        if atTop || travel.gone < -24 { if bars.small { bars.small = false } } else if travel.gone > 24, !bars.small, !finder.shown { bars.small = true }
    }
    private func reveal() { revealed = true; reveals += 1 }
    private func go(to place: Int) {
        if fullscreen { revealed = false }
        note.place = place
        if mode != "reader" { writer.keeper?.go(to: place, animated: true) }
        if mode == "reader" || mode == "split" { page?.go(to: place, animated: true) }
    }
    private func follow(_ link: String) {
        if link.hasPrefix("#") {
            let name = String(link.dropFirst()).removingPercentEncoding ?? String(link.dropFirst())
            if let place = Core.json("anchorOffset", ["markdown": note.text, "fragment": name]) as? Int { go(to: place) }
            return
        }
        if let url = URL(string: link), let scheme = url.scheme?.lowercased(), ["http", "https", "mailto", "tel"].contains(scheme) { openURL(url); return }
        if let url = library.resolve(link, from: note), let next = library.openNote(url) {
            if let part = link.split(separator: "#", maxSplits: 1).dropFirst().first {
                let name = String(part).removingPercentEncoding ?? String(part)
                let headings = Core.json("headings", ["markdown": next.text, "limit": 2000]) as? [[Any]] ?? []
                let titles = headings.map { $0.first as? String ?? "" }
                let named = (Core.json("headingNamed", ["titles": titles, "fragment": name]) as? Int).flatMap { headings.indices.contains($0) ? headings[$0].last as? Int : nil }
                if let place = named ?? Core.json("anchorOffset", ["markdown": next.text, "fragment": name]) as? Int { next.place = place; next.jump = place }
            }
            router.open(next)
        } else { say(String(localized: "Note not found")) }
    }
    private func peek(_ link: String) -> LinkPeek {
        if link.hasPrefix("#") {
            let name = String(link.dropFirst()).removingPercentEncoding ?? String(link.dropFirst())
            if let (label, words) = LinkPeek.footnote(note.text, name) { return LinkPeek(title: label, target: link, words: words) }
            return LinkPeek(title: note.name, target: link, words: LinkPeek.excerpt(note.text, name))
        }
        if let url = URL(string: link), let scheme = url.scheme?.lowercased(), ["http", "https", "mailto", "tel"].contains(scheme) { return LinkPeek(title: url.host() ?? link, target: link, web: true) }
        let shown = link.removingPercentEncoding ?? link
        guard let url = library.resolve(link, from: note), let text = library.words(of: url) else { return LinkPeek(title: shown, target: shown, missing: true) }
        let part = link.split(separator: "#", maxSplits: 1).dropFirst().first.map { String($0).removingPercentEncoding ?? String($0) } ?? ""
        return LinkPeek(title: url.deletingPathExtension().lastPathComponent, target: shown, words: LinkPeek.excerpt(text, part))
    }
    /// A tool's change: through the editor when there is one, so undo knows it.
    private func edit(_ next: String) { if mode != "reader", let keeper = writer.keeper { keeper.rewrite(next) } else { note.replaceText(next) } }
    private func say(_ words: String) {
        withAnimation { toast = words }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { withAnimation { if toast == words { toast = nil } } }
    }
}

/// The note's headings; a tap goes there.
struct ContentsSheet: View {
    let note: NoteDocument
    let go: (Int) -> Void
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        let headings = (Core.json("headings", ["markdown": note.text, "limit": 2000]) as? [[Any]] ?? []).compactMap { h -> (String, Int, Int)? in
            guard h.count == 3, let title = h[0] as? String, let level = h[1] as? Int, let place = h[2] as? Int else { return nil }
            return (title, level, place)
        }
        let least = headings.map(\.1).min() ?? 1, now = headings.lastIndex { $0.2 <= note.place } ?? 0
        NavigationStack {
            ScrollViewReader { reader in
                List(Array(headings.enumerated()), id: \.offset) { index, heading in
                    Button { dismiss(); go(heading.2) } label: {
                        Text(heading.0).fontWeight(index == now ? .semibold : .regular).foregroundStyle(index == now ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                            .padding(.leading, CGFloat(heading.1 - least) * 20).frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect)
                    }.listRowBackground(Color.clear).listRowSeparator(.hidden)
                }
                .listStyle(.plain).stretchy().scrollContentBackground(.hidden)
                .onAppear { reader.scrollTo(now, anchor: .center) }
            }
            .overlay { if headings.isEmpty { ContentUnavailableView("No headings", systemImage: "list.bullet.indent") } }
            .navigationTitle("Contents").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
