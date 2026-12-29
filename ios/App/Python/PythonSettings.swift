import SwiftUI

/// Settings › Python: the packages cells can use, added only on request.
struct PythonSettings: View {
    @State private var python = Python.shared
    @State private var spec = ""
    @State private var details = false
    @State private var erasing = false
    @State private var bytes: Int64 = 0

    var body: some View {
        ThemedForm {
            Section {
                HStack(spacing: 12) {
                    TextField("Package name, e.g. pandas", text: $spec).textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.go).onSubmit(install)
                    Button("Install", action: install).buttonStyle(.glass).disabled(python.busy != nil || spec.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                if let busy = python.busy {
                    HStack(spacing: 12) { ProgressView(); Text(busy.job == .install ? "Installing \(busy.name)…" : busy.job == .update ? "Updating \(busy.name)…" : "Removing \(busy.name)…").foregroundStyle(.secondary) }
                } else if let outcome = python.outcome {
                    VStack(alignment: .leading, spacing: 6) {
                        Label { Text(outcome.ok ? outcome.job == .install ? "\(outcome.name) installed." : outcome.job == .update ? "\(outcome.name) is up to date." : "\(outcome.name) removed." : "Couldn’t install \(outcome.name).") } icon: { Image(systemName: outcome.ok ? "checkmark.circle.fill" : "exclamationmark.triangle.fill").foregroundStyle(outcome.ok ? AnyShapeStyle(.tint) : AnyShapeStyle(.red)) }
                        if !outcome.details.isEmpty {
                            Button(details ? "Hide details" : "Show details") { withAnimation { details.toggle() } }.font(.subheadline)
                            if details { Text(outcome.details).font(.footnote.monospaced()).foregroundStyle(.secondary).textSelection(.enabled) }
                        }
                    }
                }
            } header: { Text("Packages") } footer: { Text("Run Python code blocks in Read. Python is downloaded the first time you press Run, about 13 MB, and then works offline. It never runs by itself.") }
            Section("Popular") {
                Flow(spacing: 8) {
                    ForEach(Python.popular, id: \.self) { name in
                        let here = python.packages.contains { $0.name.caseInsensitiveCompare(name) == .orderedSame }
                        Button { if !here { Task { await python.work(.install, name) } } } label: {
                            HStack(spacing: 6) { Image(systemName: here ? "checkmark" : "plus").imageScale(.small); Text(verbatim: name) }.fixedSize().font(.subheadline.weight(.medium)).padding(.horizontal, 14).frame(height: 38)
                                .foregroundStyle(here ? AnyShapeStyle(AppSettings.shared.onTint) : AnyShapeStyle(.primary)).background(here ? AnyShapeStyle(.tint) : AnyShapeStyle(.fill.tertiary), in: .capsule)
                        }.buttonStyle(.plain).disabled(python.busy != nil)
                    }
                }.padding(.vertical, 6)
            }
            Section {
                if python.packages.isEmpty { Text("No packages yet. Plain Python works without any.").foregroundStyle(.secondary) }
                ForEach(python.packages.filter(\.asked)) { one in
                    HStack {
                        VStack(alignment: .leading, spacing: 1) { Text(verbatim: one.name); Text(verbatim: one.version).font(.footnote).foregroundStyle(.secondary) }
                        Spacer()
                        Menu("More", systemImage: "ellipsis") {
                            Button("Update", systemImage: "arrow.clockwise") { Task { await python.work(.update, one.name) } }
                            Button("Remove", systemImage: "trash", role: .destructive) { Task { await python.work(.remove, one.name) } }
                        }.labelStyle(.iconOnly).frame(width: 44, height: 36).disabled(python.busy != nil)
                    }
                }
                let helpers = python.packages.filter { !$0.asked }
                if !helpers.isEmpty {
                    DisclosureGroup("Needed by these (\(helpers.count))") {
                        ForEach(helpers) { one in LabeledContent { Text(verbatim: one.version) } label: { Text(verbatim: one.name) }.font(.subheadline) }
                    }
                }
            } header: { Text("Installed (\(python.packages.filter(\.asked).count))") }
            if python.isHere {
                Section { Button("Remove Python from this device", role: .destructive) { erasing = true }.disabled(python.busy != nil) } footer: { Text("Python and its packages use \(ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)). Your notes stay as they are.") }
            }
        }
        .onChange(of: python.packages.count, initial: true) { bytes = python.bytes }
        .alert("Remove Python and its packages?", isPresented: $erasing) { Button("Remove", role: .destructive) { python.erase() }; Button("Cancel", role: .cancel) {} }
    }
    private func install() { let name = spec; Task { if await python.work(.install, name) { spec = "" } } }
}

/// Chips in rows, as many to a row as fit.
struct Flow: SwiftUI.Layout {
    var spacing: CGFloat = 8
    private func places(_ width: CGFloat, _ views: LayoutSubviews) -> ([CGPoint], CGSize) {
        var out: [CGPoint] = [], x: CGFloat = 0, y: CGFloat = 0, row: CGFloat = 0, widest: CGFloat = 0
        for view in views {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width { x = 0; y += row + spacing; row = 0 }
            out.append(CGPoint(x: x, y: y))
            x += size.width + spacing; row = max(row, size.height); widest = max(widest, x - spacing)
        }
        return (out, CGSize(width: widest, height: y + row))
    }
    func sizeThatFits(proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) -> CGSize { places(proposal.width ?? .infinity, subviews).1 }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) {
        for (view, place) in zip(subviews, places(bounds.width, subviews).0) { view.place(at: CGPoint(x: bounds.minX + place.x, y: bounds.minY + place.y), proposal: .unspecified) }
    }
}
