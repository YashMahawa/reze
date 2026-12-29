import SwiftUI

/// The first start: what Reze is, how it looks, and where to begin.
struct Welcome: View {
    let done: (Bool) -> Void
    @State private var settings = AppSettings.shared
    @State private var step = 0

    var body: some View {
        VStack(spacing: 0) {
            TabView(selection: $step) {
                hello.tag(0)
                look.tag(1)
                start.tag(2)
            }.tabViewStyle(.page(indexDisplayMode: .never))
            HStack(spacing: 7) { ForEach(0..<3) { Capsule().fill($0 == step ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary)).frame(width: $0 == step ? 20 : 7, height: 7) } }
                .animation(.snappy, value: step).padding(.bottom, 18).accessibilityElement().accessibilityLabel("\(step + 1) of 3")
            VStack(spacing: 10) {
                Button { if step < 2 { withAnimation { step += 1 } } else { done(true) } } label: {
                    Text(step < 2 ? "Continue" : "Explore the sample").font(.headline).foregroundStyle(settings.onTint).frame(maxWidth: .infinity).frame(height: 38)
                }.buttonStyle(.glassProminent)
                Button("Start with my own notes") { done(false) }.font(.body.weight(.medium)).frame(height: 38).opacity(step == 2 ? 1 : 0).disabled(step < 2).accessibilityHidden(step < 2)
            }.padding(.horizontal, 28).padding(.bottom, 12)
        }
        .frame(maxWidth: 560).frame(maxWidth: .infinity).background(settings.ground.ignoresSafeArea()).tint(settings.tint).preferredColorScheme(settings.scheme)
        .interactiveDismissDisabled()
    }
    private func page<Content: View>(_ name: LocalizedStringKey, _ line: LocalizedStringKey, @ViewBuilder _ content: () -> Content) -> some View {
        ScrollView {
            VStack(spacing: 28) {
                VStack(spacing: 10) {
                    Text(name).font(.largeTitle.bold()).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
                    Text(line).font(.body).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                content()
            }.padding(.horizontal, 28).padding(.top, 48).padding(.bottom, 20)
        }.scrollBounceBehavior(.basedOnSize).stretchy()
    }
    private var hello: some View {
        page("Welcome to Reze", "A calm place for notes, equations and ideas.") {
            Image("Logo").resizable().frame(width: 108, height: 108).clipShape(.rect(cornerRadius: 25, style: .continuous)).shadow(color: .black.opacity(0.14), radius: 16, y: 8).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 24) {
                row("folder", "Plain files", "Your notes stay in your own folders. No account.")
                row("pencil.line", "Live, Source and Read", "Write on the page itself, edit the Markdown, or settle in to read.")
                row("function", "Equations and diagrams", "Drawn on this device, with sliders you can move.")
            }
        }
    }
    private var look: some View {
        page("Make it comfortable", "You can change this any time in Settings.") {
            VStack(spacing: 22) {
                LookPicker()
                Toggle(isOn: Binding { settings.theme == "system" } set: { settings.theme = $0 ? "system" : "light" }) { Glyph("Automatic", "circle.lefthalf.filled") }
            }.padding(18).background(settings.card, in: .rect(cornerRadius: 28, style: .continuous))
            PaletteGrid().padding(18).background(settings.card, in: .rect(cornerRadius: 28, style: .continuous))
        }
    }
    private var start: some View {
        page("Your next clear thought", "The sample is a real note. Change it, keep it or throw it away.") {
            SamplePage().clipShape(.rect(cornerRadius: 26, style: .continuous))
            VStack(alignment: .leading, spacing: 24) {
                row("slider.horizontal.3", "Try things", "Move a slider, open a folded question, step through a drawing.")
                row("doc.richtext", "Export", "PDFs are typeset on this device.")
            }
        }
    }
    private func row(_ icon: String, _ name: LocalizedStringKey, _ words: LocalizedStringKey) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: icon).font(.system(size: 24, weight: .medium)).foregroundStyle(.tint).frame(width: 40)
            VStack(alignment: .leading, spacing: 2) { Text(name).font(.headline); Text(words).font(.subheadline).foregroundStyle(.secondary) }
            Spacer(minLength: 0)
        }.accessibilityElement(children: .combine)
    }
}
