import SwiftUI

/// A setting's name with its symbol on a soft tile of the theme's colour.
struct Glyph: View {
    let name: LocalizedStringKey, icon: String
    init(_ name: LocalizedStringKey, _ icon: String) { (self.name, self.icon) = (name, icon) }
    var body: some View {
        Label { Text(name).foregroundStyle(.primary) } icon: {
            Image(systemName: icon).font(.system(size: 14, weight: .semibold)).foregroundStyle(.tint)
                .frame(width: 30, height: 30).background(.tint.opacity(0.14), in: .rect(cornerRadius: 8, style: .continuous))
        }
    }
}

/// A choice shown as its quiet value, opened as a menu.
struct Choice<Value: Hashable>: View {
    let label: Glyph, to: Binding<Value>, options: [(Value, String)]
    init(_ name: LocalizedStringKey, _ icon: String, _ to: Binding<Value>, _ options: [(Value, String)]) { (label, self.to, self.options) = (Glyph(name, icon), to, options) }
    var body: some View {
        LabeledContent {
            Menu {
                Picker("", selection: to) { ForEach(options, id: \.0) { Text($0.1).tag($0.0) } }
            } label: {
                HStack(spacing: 5) {
                    Text(options.first { $0.0 == to.wrappedValue }?.1 ?? "").lineLimit(1)
                    Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold))
                }.foregroundStyle(Color.secondary)
            }
        } label: { label }
    }
}

/// An amount between two symbols that show which way it goes.
struct Amount: View {
    let name: LocalizedStringKey, value: String, small: Image, large: Image, to: Binding<Double>, range: ClosedRange<Double>, step: Double
    var body: some View {
        VStack(spacing: 6) {
            HStack { Text(name); Spacer(); Text(value).foregroundStyle(.secondary).monospacedDigit().contentTransition(.numericText()) }
            HStack(spacing: 14) {
                small.font(.footnote).frame(width: 22)
                // Steps by rounding: a stepped slider draws a dot for each.
                Slider(value: Binding { to.wrappedValue } set: { let next = ($0 / step).rounded() * step; if abs(next - to.wrappedValue) > step / 10 { to.wrappedValue = next } }, in: range) { Text(name) }
                    .accessibilityValue(value)
                    .accessibilityAdjustableAction { to.wrappedValue = min(max(to.wrappedValue + ($0 == .increment ? step : -step), range.lowerBound), range.upperBound) }
                large.font(.title3).frame(width: 22)
            }.foregroundStyle(.secondary)
        }.padding(.vertical, 4).sensoryFeedback(.selection, trigger: value)
    }
}

/// A little note in one look.
struct MiniPage: View {
    let look: Palette
    var body: some View {
        GeometryReader { room in
            let u = room.size.width / 90
            VStack(alignment: .leading, spacing: 6 * u) {
                Capsule().fill((look.heading ?? look.primary).swiftUI).frame(width: 46 * u, height: 7 * u)
                ForEach([1, 0.92, 0.6], id: \.self) { Capsule().fill(look.text.swiftUI.opacity(0.32)).frame(width: 68 * u * $0, height: 3.6 * u) }
                RoundedRectangle(cornerRadius: 6 * u, style: .continuous).fill(look.high.swiftUI).frame(height: 24 * u)
                    .overlay(alignment: .leading) { Capsule().fill(look.primary.swiftUI).frame(width: 30 * u, height: 4 * u).padding(.leading, 8 * u) }
                ForEach([0.95, 0.5], id: \.self) { Capsule().fill(look.text.swiftUI.opacity(0.32)).frame(width: 68 * u * $0, height: 3.6 * u) }
            }
            .padding(.horizontal, 11 * u).padding(.top, 15 * u).frame(width: room.size.width, height: room.size.height, alignment: .topLeading)
            .background(look.surface.swiftUI)
        }
    }
}

/// Light, dark or black, as pages to tap.
struct LookPicker: View {
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        let now = settings.mode(dark: scheme == .dark)
        HStack(spacing: 14) {
            ForEach([Palette.Mode.light, .dark, .black], id: \.self) { mode in
                let on = now == mode
                Button { withAnimation(.snappy) { settings.theme = mode.rawValue } } label: {
                    VStack(spacing: 10) {
                        MiniPage(look: Palettes.look(settings, mode)).aspectRatio(0.72, contentMode: .fit).clipShape(.rect(cornerRadius: 16, style: .continuous))
                            .overlay { RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(.primary.opacity(0.14), lineWidth: 1) }
                            .padding(4)
                            .overlay { RoundedRectangle(cornerRadius: 20, style: .continuous).strokeBorder(.tint, lineWidth: 2.5).opacity(on ? 1 : 0) }
                        Text(mode == .light ? "Light" : mode == .dark ? "Dark" : "Black").font(.subheadline.weight(on ? .semibold : .regular)).foregroundStyle(.primary)
                        Image(systemName: on ? "checkmark.circle.fill" : "circle").font(.title3).foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary)).contentTransition(.symbolEffect(.replace))
                    }.frame(maxWidth: 150).contentShape(.rect)
                }.buttonStyle(TileStyle()).accessibilityAddTraits(on ? .isSelected : [])
            }
        }.frame(maxWidth: .infinity).padding(.vertical, 10).sensoryFeedback(.selection, trigger: now)
    }
}

/// The palettes with their names; choosing one leaves a custom theme.
struct PaletteGrid: View {
    @State private var settings = AppSettings.shared
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 4), spacing: 16) {
            ForEach(Palettes.all, id: \.id) { palette in
                let on = settings.themeDocument == nil && settings.accent == palette.id
                Button { withAnimation(.snappy) { settings.clearPattern(); settings.customTheme = ""; settings.accent = palette.id } } label: {
                    VStack(spacing: 7) {
                        let colours = Palettes.swatch(palette.id, dark: scheme == .dark)
                        SwatchCircle(colours: colours).frame(width: 46, height: 46)
                            .overlay {
                                Image(systemName: "checkmark").font(.system(size: 11, weight: .heavy)).foregroundStyle(colours[0].swiftUI).frame(width: 24, height: 24)
                                    .background(Color(uiColor: .systemBackground), in: .circle).opacity(on ? 1 : 0).scaleEffect(on ? 1 : 0.4)
                            }
                            .padding(5).overlay { Circle().strokeBorder(colours[0].swiftUI, lineWidth: 2.5).opacity(on ? 1 : 0) }
                        Text(palette.name).font(.caption).foregroundStyle(on ? .primary : .secondary).lineLimit(1).minimumScaleFactor(0.7)
                    }.frame(maxWidth: .infinity).contentShape(.rect)
                }.buttonStyle(TileStyle()).accessibilityAddTraits(on ? .isSelected : [])
            }
        }.padding(.vertical, 8).sensoryFeedback(.selection, trigger: settings.accent)
    }
}

/// A palette in a circle: one colour, or a half and two quarters for one with several.
struct SwatchCircle: View {
    let colours: [Colour]
    var body: some View {
        Canvas { context, size in
            let all = CGRect(origin: .zero, size: size), middle = CGPoint(x: size.width / 2, y: size.height / 2), far = size.width
            guard colours.count > 2 else { return context.fill(Path(all), with: .color(colours[0].swiftUI)) }
            for (colour, from, to) in [(colours[0], 135.0, 315.0), (colours[1], 315.0, 405.0), (colours[2], 45.0, 135.0)] {
                // A hair wider than its share, so no seam shows between two.
                let slice = Path { $0.move(to: middle); $0.addArc(center: middle, radius: far, startAngle: .degrees(from - 0.4), endAngle: .degrees(to + 0.4), clockwise: false); $0.closeSubpath() }
                context.fill(slice, with: .color(colour.swiftUI))
            }
        }.clipShape(.circle).overlay { Circle().strokeBorder(.primary.opacity(0.1), lineWidth: 1) }.accessibilityHidden(true)
    }
}

/// Reading fonts, each shown in itself.
struct FontCards: View {
    @State private var settings = AppSettings.shared
    let families: [String], add: () -> Void
    var body: some View {
        ScrollViewReader { reader in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(ReadingSettings.fonts.map { ($0.0, $0.1) } + families.map { ($0, $0) }, id: \.0) { id, name in
                        let on = settings.font == id
                        Button { withAnimation(.snappy) { settings.font = id } } label: {
                            card(on) { Text(verbatim: "Aa").font(Font(Fonts.font(id, 30, weight: 600))).foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary)) } name: { Text(name) }
                        }.buttonStyle(TileStyle()).id(id).accessibilityLabel(name).accessibilityAddTraits(on ? .isSelected : [])
                    }
                    Button(action: add) { card(false) { Image(systemName: "plus").font(.title2.weight(.medium)).foregroundStyle(.tint) } name: { Text("Import font…") } }.buttonStyle(TileStyle())
                }.padding(.horizontal, 16).padding(.vertical, 12)
            }.onAppear { reader.scrollTo(settings.font, anchor: .center) }
        }.sensoryFeedback(.selection, trigger: settings.font)
    }
    private func card<Top: View, Name: View>(_ on: Bool, @ViewBuilder _ top: () -> Top, @ViewBuilder name: () -> Name) -> some View {
        VStack(spacing: 6) { top().frame(height: 42); name().font(.caption).foregroundStyle(on ? .primary : .secondary).lineLimit(1).minimumScaleFactor(0.75) }
            .padding(.horizontal, 8).frame(width: 106, height: 92)
            .background(on ? AnyShapeStyle(.tint.opacity(0.12)) : AnyShapeStyle(.primary.opacity(0.045)), in: .rect(cornerRadius: 18, style: .continuous))
            .overlay { RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(.tint, lineWidth: 2).opacity(on ? 1 : 0) }
    }
}
