import SwiftUI

/// One note: read, or written as Source, with glass bars that step aside.
struct NoteView: View {
    @Bindable var note: NoteDocument
    @State private var settings = AppSettings.shared
    @State private var library = Library.shared
    @State private var page: ReadPage?
    @State private var small = false
    @State private var writer = Writer()
    @State private var fullscreen = false
    @State private var contents = false
    @State private var exporting = false
    @State private var renaming = false
    @State private var name = ""
    @State private var toast: String?
    @State private var top: CGFloat = 0
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL

    private var bare: Bool { small || fullscreen }

    var body: some View {
        let palette = settings.palette(settings.mode(dark: scheme == .dark, fullscreen: fullscreen))
        GeometryReader { room in
            Group {
                if note.mode == "reader" {
                    ReadPageView(text: note.text, style: .make(settings, palette, note: note), widthPercent: settings.widthPercent,
                                 insets: UIEdgeInsets(top: max(top, room.safeAreaInsets.top), left: 0, bottom: room.safeAreaInsets.bottom + 56, right: 0),
                                 place: note.place, folds: note.folds, setUp: setUp)
                } else {
EditorView(note: note, style: .make(settings, palette, note: note), widthPercent: settings.widthPercent,
                               insets: UIEdgeInsets(top: max(top, room.safeAreaInsets.top), left: 0, bottom: room.safeAreaInsets.bottom + 56, right: 0), writer: writer,
                               actions: .init(link: follow, message: say, scrolled: scrolled, tapped: {}))
                }
            }
            .ignoresSafeArea()
            .onChange(of: room.safeAreaInsets.top, initial: true) { _, now in top = max(top, now) }
        }
        .background(palette.surface.swiftUI.ignoresSafeArea())
        .overlay(alignment: .bottom) { bottomBar }
        .overlay(alignment: .top) { if bare { smallTitle } }
        .overlay(alignment: .bottom) { if let toast { Text(toast).font(.subheadline.weight(.medium)).padding(.horizontal, 18).padding(.vertical, 11).glassEffect().padding(.bottom, 74).transition(.opacity.combined(with: .move(edge: .bottom))) } }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { bar }
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar(bare ? .hidden : .visible, for: .navigationBar)
        .statusBarHidden(fullscreen)
        .animation(.snappy(duration: 0.28), value: bare)
        .sheet(isPresented: $contents) { ContentsSheet(note: note) { go(to: $0) } }
        .sheet(isPresented: $exporting) { ExportSheet(note: note) }
        .alert("Rename note", isPresented: $renaming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { library.rename(note.url, to: name) }
        }
        .alert("Changed on disk", isPresented: .constant(note.conflicted)) {
            Button("Reload from disk", role: .destructive) { note.reload() }
            Button("Keep mine") { note.save(overwriting: true) }
        } message: { Text("This note was changed by another app while you were editing it.") }
        .onChange(of: note.jump, initial: true) { _, to in if let to { note.jump = nil; go(to: to) } }
        .onDisappear { note.save(); library.remember(note) }
    }

    // MARK: Bars

    @ToolbarContentBuilder private var bar: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            Menu {
                Section("Open notes") {
                    ForEach(library.open) { other in
                        Button { Router.shared.swap(other) } label: { if other === note { Label(other.name, systemImage: "checkmark") } else { Text(other.name) } }
                    }
                }
            } label: {
                HStack(spacing: 5) { Text(note.name).font(.headline).lineLimit(1); Image(systemName: "chevron.down").font(.caption2.weight(.bold)).foregroundStyle(.secondary) }
                    .padding(.horizontal, 16).frame(height: 44).contentShape(.capsule)
            }
            .buttonStyle(.plain).tint(.primary).glassEffect(.regular.interactive(), in: .capsule)
        }
        ToolbarItemGroup(placement: .topBarTrailing) {
            if writer.writing {
                Button("Undo", systemImage: "arrow.uturn.backward") { writer.run("undo") }.disabled(!writer.canUndo).tint(.primary)
                Button("Done", systemImage: "keyboard.chevron.compact.down") { writer.view?.resignFirstResponder() }.tint(.primary)
            }
            Menu("More", systemImage: "ellipsis") {
                if writer.writing { Button("Redo", systemImage: "arrow.uturn.forward") { writer.run("redo") }.disabled(!writer.canRedo); Divider() }
                Button("Save", systemImage: "square.and.arrow.down") { note.save(); say("Saved") }
                Button("Export", systemImage: "square.and.arrow.up") { note.save(); exporting = true }
                Divider()
                Button("Rename note", systemImage: "pencil") { name = note.name; renaming = true }
                Button("Close note", systemImage: "xmark") { library.close(note); if Router.shared.wide { Router.shared.beside = library.open.first } else { Router.shared.paths[Router.shared.tab]?.removeLast() } }
            }.tint(.primary)
        }
    }

    @ViewBuilder private var bottomBar: some View {
        if writer.writing, note.mode != "reader" {
            if settings.formatButtons { FormattingBar(writer: writer).padding(.horizontal, 10).padding(.bottom, 8) }
        } else {
            restingBar
        }
    }
    @ViewBuilder private var restingBar: some View {
        if fullscreen {
            HStack { Spacer(); round("Exit full screen", "arrow.down.right.and.arrow.up.left") { fullscreen = false } }.padding(.horizontal, 20)
        } else if small {
            Button { small = false } label: { Text(modeName(note.mode)).font(.subheadline.weight(.semibold)).foregroundStyle(.tint).padding(.horizontal, 18).frame(height: 34).contentShape(.capsule) }
                .buttonStyle(.plain).glassEffect(.regular.interactive(), in: .capsule)
        } else {
            GlassEffectContainer(spacing: 10) {
                HStack(spacing: 10) {
                    round("Contents", "list.bullet") { contents = true }
                    HStack(spacing: 0) {
                        ForEach(["live", "editor", "reader"], id: \.self) { mode in
                            Button { note.mode = mode } label: {
                                Text(modeName(mode)).font(.subheadline.weight(note.mode == mode ? .semibold : .medium)).foregroundStyle(note.mode == mode ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                                    .frame(maxWidth: .infinity).frame(height: 40)
                                    .background { if note.mode == mode { Capsule().fill(settings.palette(settings.mode(dark: scheme == .dark, fullscreen: false)).high.swiftUI.opacity(0.85)) } }.contentShape(.capsule)
                            }.buttonStyle(.plain).accessibilityAddTraits(note.mode == mode ? .isSelected : [])
                        }
                    }
                    .padding(4).frame(maxWidth: 260).glassEffect(.regular.interactive(), in: .capsule)
                    round("Full screen", "arrow.up.left.and.arrow.down.right") { fullscreen = true }
                }
            }.padding(.horizontal, 20)
        }
    }
    private var smallTitle: some View {
        Button { fullscreen = false; small = false } label: { Text(note.name).font(.footnote.weight(.semibold)).lineLimit(1).padding(.horizontal, 14).frame(height: 28).contentShape(.capsule) }
            .buttonStyle(.plain).glassEffect(.regular.interactive(), in: .capsule).opacity(fullscreen ? 0 : 1)
    }
    private func round(_ name: LocalizedStringKey, _ icon: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(width: 48, height: 48).contentShape(.circle) }
            .buttonStyle(.plain).glassEffect(.regular.interactive(), in: .circle).accessibilityLabel(name)
    }
    private func modeName(_ mode: String) -> LocalizedStringKey { mode == "editor" ? "Source" : mode == "live" ? "Live" : "Read" }

    // MARK: The page

    private func setUp(_ page: ReadPage) {
        DispatchQueue.main.async { self.page = page }
        page.onPlace = { [weak note] in note?.place = $0 }
        page.onFolds = { [weak note] in note?.folds = $0 }
        page.onTick = { [weak note] in note?.tick($0) }
        page.onScroll = scrolled
        page.onLink = follow
        page.onMessage = { say($0) }
    }
    private func scrolled(_ moved: CGFloat, _ atTop: Bool) {
        if atTop || moved < -14 { if small { small = false } } else if moved > 3, !small, !fullscreen { small = true }
    }
    private func go(to place: Int) {
        note.place = place
        if note.mode == "reader" { page?.go(to: place, animated: true) } else { writer.keeper?.go(to: place, animated: true) }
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
            Router.shared.open(next)
        } else { say(String(localized: "Note not found")) }
    }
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
                .listStyle(.plain).scrollContentBackground(.hidden)
                .onAppear { reader.scrollTo(now, anchor: .center) }
            }
            .overlay { if headings.isEmpty { ContentUnavailableView("No headings", systemImage: "list.bullet.indent") } }
            .navigationTitle("Contents").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
