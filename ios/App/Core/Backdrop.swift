import SwiftUI

/// What an imported theme puts behind the page: a pattern in the app's own
/// geometry, or a still picture. The rules are Android's (`ThemeSwatches.kt`, `ThemeArtwork.kt`).
struct Backdrop: View {
    let theme: [String: Any], mode: Palette.Mode
    @State private var settings = AppSettings.shared

    struct Pattern { var kind = "none", colour = Colour(0x82708e), opacity = 0.06, spacing = 24.0, angle = 0.0, size = 24.0 }

    static func variant(_ theme: [String: Any], _ mode: Palette.Mode) -> [String: Any]? {
        let all = theme["variants"] as? [String: Any]
        return (all?[mode.rawValue] ?? (mode == .black ? all?["dark"] : nil)) as? [String: Any]
    }
    /// The theme's own pattern with the reader's changes over it.
    static func pattern(_ theme: [String: Any], _ mode: Palette.Mode, _ settings: AppSettings) -> Pattern {
        let look = variant(theme, mode), own = look?["background"] as? [String: Any]
        var out = Pattern()
        func number(_ key: String, _ fallback: Double) -> Double { (own?[key] as? NSNumber)?.doubleValue ?? fallback }
        out.kind = own?["pattern"] as? String ?? "none"
        out.colour = Colour(hex: own?["color"] as? String) ?? Colour(hex: (look?["colors"] as? [String: Any])?["primary"] as? String) ?? out.colour
        (out.opacity, out.spacing, out.angle, out.size) = (number("opacity", 0.06), number("spacing", 24), number("angle", 0), number("size", 24))
        if !settings.patternKind.isEmpty { out.kind = settings.patternKind }
        if settings.patternOpacity >= 0 { out.opacity = settings.patternOpacity }
        if settings.patternSize > 0 { out.size = settings.patternSize }
        if settings.patternSpacing > 0 { out.spacing = settings.patternSpacing }
        out.opacity = min(max(out.opacity, 0), 0.25)
        out.spacing = min(max(out.spacing, 12), 192).rounded()
        out.size = min(min(max(out.size, 8), 64), out.spacing * 0.8)
        return out
    }

    var body: some View {
        let pattern = Self.pattern(theme, mode, settings)
        ZStack {
            if let art = (Self.variant(theme, mode)?["artwork"] as? [String: Any])?["reader"] as? [String: Any], let picture = Artwork.picture(theme, art) {
                let opacity = min(max((art["opacity"] as? NSNumber)?.doubleValue ?? 0.06, 0), 0.25), place = alignment(art["position"] as? String ?? "center")
                GeometryReader { room in
                    Group {
                        switch art["fit"] as? String {
                        case "tile": Image(uiImage: Artwork.tile(picture, (art["tileSize"] as? NSNumber)?.doubleValue ?? 0)).resizable(resizingMode: .tile)
                        case "contain": Image(uiImage: picture).resizable().scaledToFit()
                        default: Image(uiImage: picture).resizable().scaledToFill()
                        }
                    }.frame(width: room.size.width, height: room.size.height, alignment: place).clipped()
                }.opacity(opacity)
            }
            if pattern.kind != "none" { Canvas { context, size in Self.draw(pattern, in: &context, size) } }
        }
        .ignoresSafeArea().allowsHitTesting(false).accessibilityHidden(true)
    }
    private func alignment(_ words: String) -> Alignment {
        Alignment(horizontal: words.contains("left") ? .leading : words.contains("right") ? .trailing : .center, vertical: words.contains("top") ? .top : words.contains("bottom") ? .bottom : .center)
    }

    private static func draw(_ pattern: Pattern, in context: inout GraphicsContext, _ size: CGSize) {
        let ink = GraphicsContext.Shading.color(pattern.colour.swiftUI.opacity(pattern.opacity)), step = pattern.spacing
        func tiles(_ shape: Path) {
            var all = Path()
            for y in stride(from: 0, to: size.height, by: step) { for x in stride(from: 0, to: size.width, by: step) { all.addPath(shape, transform: .init(translationX: x, y: y)) } }
            context.fill(all, with: ink)
        }
        switch pattern.kind {
        case "dots": tiles(Path(ellipseIn: CGRect(x: step / 2 - 1.3, y: step / 2 - 1.3, width: 2.6, height: 2.6)))
        case "grid":
            var lines = Path()
            for y in stride(from: 0, to: size.height, by: step) { lines.addRect(CGRect(x: 0, y: y, width: size.width, height: 1)) }
            for x in stride(from: 0, to: size.width, by: step) { lines.addRect(CGRect(x: x, y: 0, width: 1, height: size.height)) }
            context.fill(lines, with: ink)
        case "diagonal":
            let count = Int(ceil(hypot(size.width, size.height) / step)), reach = Double(count) * step
            var lines = Path()
            for line in -count...count { lines.move(to: CGPoint(x: Double(line) * step, y: -reach)); lines.addLine(to: CGPoint(x: Double(line) * step, y: reach)) }
            context.stroke(lines.applying(.init(rotationAngle: ((pattern.angle == 0 ? 45 : pattern.angle) - 90) * .pi / 180)), with: ink, lineWidth: 1)
        case "gradient":
            let turn = pattern.angle * .pi / 180, dx = sin(turn) * size.width / 2, dy = -cos(turn) * size.height / 2, colour = pattern.colour.swiftUI
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .linearGradient(Gradient(colors: [colour.opacity(0), colour.opacity(pattern.opacity)]),
                startPoint: CGPoint(x: size.width / 2 - dx, y: size.height / 2 - dy), endPoint: CGPoint(x: size.width / 2 + dx, y: size.height / 2 + dy)))
        case "paws":
            var paw = Path()
            for (x, y, w, h, turn) in [(6.0, 12.0, 3.6, 5.0, -28.0), (13, 6.5, 3.5, 4.8, -9), (21, 7, 3.5, 4.8, 12), (27, 13, 3.5, 4.8, 30)] {
                paw.addPath(Path(ellipseIn: CGRect(x: -w, y: -h, width: w * 2, height: h * 2)), transform: CGAffineTransform(translationX: x, y: y).rotated(by: turn * .pi / 180))
            }
            func point(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: x, y: y) }
            paw.move(to: point(7.5, 24))
            paw.addCurve(to: point(16.5, 13), control1: point(7.5, 20), control2: point(12.5, 13))
            paw.addCurve(to: point(25.5, 24), control1: point(20.5, 13), control2: point(25.5, 20))
            paw.addCurve(to: point(16.5, 27), control1: point(25.5, 30), control2: point(19.5, 27))
            paw.addCurve(to: point(7.5, 24), control1: point(13.5, 27), control2: point(7.5, 30))
            let scale = pattern.size / 32
            tiles(paw.applying(CGAffineTransform(translationX: step / 2, y: step / 2).rotated(by: pattern.angle * .pi / 180).scaledBy(x: scale, y: scale).translatedBy(x: -16, y: -16)))
        default: break
        }
    }
}

/// A theme's pictures, drawn once.
enum Artwork {
    private static let kept = NSCache<NSString, UIImage>()
    static func picture(_ theme: [String: Any], _ art: [String: Any]) -> UIImage? {
        guard var source = art["image"] as? String else { return nil }
        if source.hasPrefix("asset:") { source = (theme["assets"] as? [String: Any])?[String(source.dropFirst(6))] as? String ?? "" }
        let key = "\(source.count)|\(source.hashValue)" as NSString
        if let known = kept.object(forKey: key) { return known }
        let data: Data?, vector: Bool
        if source.hasPrefix("file:") {
            // Only an imported theme's own pictures.
            let file = URL(filePath: String(source.dropFirst(5))).standardizedFileURL
            guard file.path.hasPrefix(Themes.folder + "/") else { return nil }
            (data, vector) = (try? Data(contentsOf: file), file.pathExtension == "svg")
        } else {
            guard source.hasPrefix("data:image/"), let comma = source.firstIndex(of: ",") else { return nil }
            (data, vector) = (Data(base64Encoded: String(source[source.index(after: comma)...])), source.hasPrefix("data:image/svg"))
        }
        guard let data else { return nil }
        let made = vector ? String(data: data, encoding: .utf8).flatMap { Core.pictures("svg", ["source": $0, "width": 1024, "density": 2, "body": 0]).first ?? nil }.map { UIImage(cgImage: $0.image, scale: 2, orientation: .up) } : UIImage(data: data)
        if let made { kept.setObject(made, forKey: key) }
        return made
    }
    static func tile(_ picture: UIImage, _ wide: Double) -> UIImage {
        let width = min(max(wide > 0 ? wide : picture.size.width, 48), 512), size = CGSize(width: width, height: max(width * picture.size.height / max(picture.size.width, 1), 16))
        return UIGraphicsImageRenderer(size: size).image { _ in picture.draw(in: CGRect(origin: .zero, size: size)) }
    }
}
