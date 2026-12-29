import SwiftUI
import UIKit

/// An sRGB colour as numbers, for the contrast rules every Reze app shares.
struct Colour: Hashable {
    var r: Double, g: Double, b: Double, a: Double = 1

    init(_ r: Double, _ g: Double, _ b: Double, _ a: Double = 1) { (self.r, self.g, self.b, self.a) = (r, g, b, a) }
    init(_ rgb: Int) { self.init(Double(rgb >> 16 & 255) / 255, Double(rgb >> 8 & 255) / 255, Double(rgb & 255) / 255) }
    init?(hex: String?) {
        guard let hex, hex.count == 7, hex.hasPrefix("#"), let value = Int(hex.dropFirst(), radix: 16) else { return nil }
        self.init(value)
    }

    static let white = Colour(0xffffff), black = Colour(0)

    var rgb: Int { Int((r * 255).rounded()) << 16 | Int((g * 255).rounded()) << 8 | Int((b * 255).rounded()) }
    /// `0xAARRGGBB`, opaque, as the core takes a colour.
    var argb: Int { 0xff00_0000 | rgb }
    var hex: String { String(format: "#%06x", rgb) }
    var ui: UIColor { UIColor(red: r, green: g, blue: b, alpha: a) }
    var cg: CGColor { ui.cgColor }
    var swiftUI: Color { Color(.sRGB, red: r, green: g, blue: b, opacity: a) }

    var luminance: Double {
        func linear(_ c: Double) -> Double { c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    func contrast(_ other: Colour) -> Double {
        let (a, b) = (luminance, other.luminance)
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }
    func alpha(_ a: Double) -> Colour { Colour(r, g, b, a) }
    /// This colour with `amount` of `ink` mixed in.
    func mixed(_ ink: Colour, _ amount: Double) -> Colour {
        Colour(r + (ink.r - r) * amount, g + (ink.g - g) * amount, b + (ink.b - b) * amount)
    }
    /// Mixed towards `ink` until it stands out from every one of `grounds`.
    func standingOut(_ ink: Colour, _ grounds: [Colour], _ least: Double) -> Colour {
        let mixes = (0...12).map { mixed(ink, Double($0) * 0.05) }
        return mixes.first { c in grounds.allSatisfy { c.contrast($0) >= least } } ?? mixes.last!
    }
    /// Lighter on a dark `ground`, or darker on a light one, until it reads on it. Its hue stays.
    func legible(on ground: Colour, _ least: Double = 4.5) -> Colour {
        if contrast(ground) >= least { return self }
        let (h, s, start) = hsl
        var l = start
        let step = ground.contrast(.black) > ground.contrast(.white) ? -0.02 : 0.02
        var out = self
        while out.contrast(ground) < least, (0.08..<0.94).contains(l + step) {
            l += step
            out = Colour(h: h, s: s, l: l)
        }
        return out
    }

    private var hsl: (Double, Double, Double) {
        let high = max(r, g, b), low = min(r, g, b), l = (high + low) / 2, d = high - low
        guard d > 0 else { return (0, 0, l) }
        let s = d / (1 - abs(2 * l - 1))
        let h = high == r ? ((g - b) / d).truncatingRemainder(dividingBy: 6) : high == g ? (b - r) / d + 2 : (r - g) / d + 4
        return ((h * 60 + 360).truncatingRemainder(dividingBy: 360), s, l)
    }
    private init(h: Double, s: Double, l: Double) {
        let c = (1 - abs(2 * l - 1)) * s, m = l - c / 2
        let x = c * (1 - abs((h / 60).truncatingRemainder(dividingBy: 2) - 1))
        let (r, g, b): (Double, Double, Double) = switch Int(h / 60) {
        case 0: (c, x, 0)
        case 1: (x, c, 0)
        case 2: (0, c, x)
        case 3: (0, x, c)
        case 4: (x, 0, c)
        default: (c, 0, x)
        }
        self.init(r + m, g + m, b + m)
    }
}
