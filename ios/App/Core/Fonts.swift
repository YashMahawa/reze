import CoreText
import UIKit

/// The fonts a note is set in. Manrope and JetBrains Mono are variable fonts
/// Reze carries on every platform; the rest are the system's or the user's own.
enum Fonts {
    private static let lock = NSLock()
    private static var cache: [String: CTFont] = [:]
    private static var files: [String: CTFontDescriptor] = [:]

    private static func bundled(_ file: String) -> CTFontDescriptor? {
        if let known = files[file] { return known }
        guard let url = Bundle.main.url(forResource: file, withExtension: "ttf"),
              let found = (CTFontManagerCreateFontDescriptorsFromURL(url as CFURL) as? [CTFontDescriptor])?.first else { return nil }
        files[file] = found
        return found
    }

    /// Fonts came or went.
    static func forget() { lock.lock(); cache = [:]; lock.unlock() }

    /// `family` is a reading font's name in Settings.
    static func font(_ family: String, _ size: CGFloat, weight: Int = 400, italic: Bool = false) -> CTFont {
        let key = "\(family)|\(size)|\(weight)|\(italic)"
        lock.lock()
        defer { lock.unlock() }
        if let known = cache[key] { return known }
        let made = make(family, size, weight, italic)
        cache[key] = made
        return made
    }

    static func ui(_ family: String, _ size: CGFloat, weight: Int = 400, italic: Bool = false) -> UIFont {
        font(family, size, weight: weight, italic: italic) as UIFont
    }

    private static func make(_ family: String, _ size: CGFloat, _ weight: Int, _ italic: Bool) -> CTFont {
        // Neither has a drawn italic: they lean, as on Android.
        var lean = CGAffineTransform(a: 1, b: 0, c: 0.22, d: 1, tx: 0, ty: 0)
        func variable(_ file: String, _ heaviest: Int) -> CTFont? {
            bundled(file).map {
                let weighted = CTFontDescriptorCreateCopyWithVariation($0, 0x77676874 as CFNumber, CGFloat(min(weight, heaviest)))
                return withUnsafePointer(to: &lean) { CTFontCreateWithFontDescriptor(weighted, size, italic ? $0 : nil) }
            }
        }
        let uiWeight: UIFont.Weight = weight >= 800 ? .heavy : weight >= 700 ? .bold : weight >= 600 ? .semibold : weight >= 500 ? .medium : .regular
        func system(_ design: UIFontDescriptor.SystemDesign) -> CTFont {
            var d = UIFont.systemFont(ofSize: size, weight: uiWeight).fontDescriptor
            d = d.withDesign(design) ?? d
            if italic { d = d.withSymbolicTraits(d.symbolicTraits.union(.traitItalic)) ?? d }
            return UIFont(descriptor: d, size: size) as CTFont
        }
        switch family {
        case "mono": return variable("JetBrainsMono", 800) ?? system(.monospaced)
        case "serif": return variable("NotoSerif", 900) ?? system(.serif)
        case "system", "roboto", "noto": return system(.default)
        case "newyork": return system(.serif)
        case "rounded": return system(.rounded)
        case "", "sans", "Manrope": return variable("Manrope", 800) ?? system(.default)
        default:
            // A variable font added here is set to the very weight asked for.
            if let files = FontLibrary.files(family), let found = (CTFontManagerCreateFontDescriptorsFromURL((italic ? files.italic ?? files.upright : files.upright) as CFURL) as? [CTFontDescriptor])?.first {
                let axes = CTFontCopyVariationAxes(CTFontCreateWithFontDescriptor(found, size, nil)) as? [[String: Any]] ?? []
                if let axis = axes.first(where: { ($0[kCTFontVariationAxisIdentifierKey as String] as? Int) == 0x77676874 }) {
                    let low = axis[kCTFontVariationAxisMinimumValueKey as String] as? Double ?? 100, high = axis[kCTFontVariationAxisMaximumValueKey as String] as? Double ?? 900
                    let weighted = CTFontDescriptorCreateCopyWithVariation(found, 0x77676874 as CFNumber, CGFloat(min(max(Double(weight), low), high)))
                    return withUnsafePointer(to: &lean) { CTFontCreateWithFontDescriptor(weighted, size, italic && files.italic == nil ? $0 : nil) }
                }
            }
            // The phone's own, or one the user added, by its family name.
            guard UIFont.familyNames.contains(family) else { return variable("Manrope", 800) ?? system(.default) }
            let d = UIFontDescriptor(fontAttributes: [.family: family, .traits: [UIFontDescriptor.TraitKey.weight: uiWeight]])
            var made = UIFont(descriptor: d, size: size)
            if italic, let leaning = made.fontDescriptor.withSymbolicTraits(.traitItalic) { made = UIFont(descriptor: leaning, size: size) }
            return made as CTFont
        }
    }
}
