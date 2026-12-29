import SwiftUI

/// The theme on the app's own screens: iOS's layout and glass, on the palette's
/// surfaces, so a note and the lists around it read as one app in every preset.
extension AppSettings {
    private func dynamic(_ pick: @escaping (Palette, Palette.Mode) -> Colour) -> Color {
        Color(uiColor: UIColor { [self] traits in
            let mode = mode(dark: traits.userInterfaceStyle == .dark)
            return pick(palette(mode), mode).ui
        })
    }
    /// Behind cards: a shade under the page in light, the page itself in dark.
    var ground: Color { dynamic { palette, mode in mode == .light ? palette.low : palette.surface } }
    /// The iPad's sidebar.
    var side: Color { dynamic { palette, _ in palette.low } }
    var card: Color {
        dynamic { palette, mode in
            switch mode {
            case .light: palette.surface.mixed(.white, 0.6)
            case .dark: palette.low.mixed(palette.high, 0.3)
            case .black: palette.low.mixed(palette.high, 0.5)
            }
        }
    }
    /// Words and icons on the accent: the dark looks have pale accents, where white can't be read.
    var onTint: Color { dynamic { palette, _ in palette.onPrimary } }
}

/// A `Form` on the theme's surfaces.
struct ThemedForm<Content: View>: View {
    @ViewBuilder var content: () -> Content
    var body: some View {
        Form { Group(content: content).listRowBackground(AppSettings.shared.card) }
            .stretchy().scrollContentBackground(.hidden).background(AppSettings.shared.ground.ignoresSafeArea())
    }
}

/// A `List` of cards on the theme's surfaces.
struct ThemedList<Content: View>: View {
    @ViewBuilder var content: () -> Content
    var body: some View {
        List { Group(content: content).listRowBackground(AppSettings.shared.card) }
            .stretchy().scrollContentBackground(.hidden).background(AppSettings.shared.ground.ignoresSafeArea())
    }
}

extension View {
    /// A plain list on the note's own page colour. The iPad's sidebar keeps its glass.
    /// A sidebar takes the shade behind cards, so it parts from the page beside it.
    func themedList(sidebar: Bool = false) -> some View {
        stretchy().scrollContentBackground(.hidden).background((sidebar ? AppSettings.shared.side : AppSettings.shared.surface).ignoresSafeArea())
    }
}
