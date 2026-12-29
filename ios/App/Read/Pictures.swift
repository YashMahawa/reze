import ImageIO
import UIKit

/// The pictures and drawings of notes, drawn once for a width and look.
enum Pictures {
    final class Picture {
        let image: CGImage
        /// Size in points as the note shows it before it is fitted to the column.
        let natural: CGSize
        init(_ image: CGImage, _ natural: CGSize) { (self.image, self.natural) = (image, natural) }
    }
    private static let cache: NSCache<NSString, Picture> = { let c = NSCache<NSString, Picture>(); c.totalCostLimit = 64 << 20; return c }()
    private static let lock = NSLock()
    private static var sizes: [String: CGSize] = [:]

    enum Source {
        case mermaid(String)
        case svg(String)
        case file(Asset)

        var isDrawing: Bool {
            switch self {
            case .mermaid, .svg: true
            case .file(let asset): asset.isSvg
            }
        }
        var key: String {
            switch self {
            case .mermaid(let text): "m\(text.hashValue)|\(text.utf16.count)"
            case .svg(let text): "s\(text.hashValue)|\(text.utf16.count)"
            case .file(let asset): "f\(asset.key)"
            }
        }
    }

    static func key(_ source: Source, _ style: ReadStyle, width: CGFloat, body: CGFloat) -> String {
        "\(source.key)|\(width)|\(body)|\(style.paper.rgb)|\(style.ink.rgb)|\(style.palette.primary.rgb)|\(style.imageMode)|\(style.svgMode)|\(style.display)"
    }

    /// The size a picture takes, without keeping its pixels in memory for rows far away.
    static func size(_ source: Source, _ style: ReadStyle, width: CGFloat, body: CGFloat) -> CGSize? {
        let key = key(source, style, width: width, body: body)
        lock.lock()
        let known = sizes[key]
        lock.unlock()
        if let known { return known }
        if case .file(let asset) = source, !asset.isSvg {
            guard let data = asset.data(), let found = header(data) else { return nil }
            keep(key, found)
            return found
        }
        return load(source, style, width: width, body: body)?.natural
    }

    private static func keep(_ key: String, _ size: CGSize) {
        lock.lock()
        sizes[key] = size
        lock.unlock()
    }

    private static func header(_ data: Data) -> CGSize? {
        guard let file = CGImageSourceCreateWithData(data as CFData, nil),
              let info = CGImageSourceCopyPropertiesAtIndex(file, 0, nil) as? [CFString: Any],
              let w = (info[kCGImagePropertyPixelWidth] as? NSNumber)?.doubleValue, let h = (info[kCGImagePropertyPixelHeight] as? NSNumber)?.doubleValue else { return nil }
        let turned = ((info[kCGImagePropertyOrientation] as? NSNumber)?.intValue ?? 1) > 4
        return turned ? CGSize(width: h, height: w) : CGSize(width: w, height: h)
    }

    static func cached(_ key: String) -> Picture? { cache.object(forKey: key as NSString) }

    /// Draws or decodes a picture no wider than `width` points. Never on the main thread.
    static func load(_ source: Source, _ style: ReadStyle, width: CGFloat, body: CGFloat) -> Picture? {
        let key = key(source, style, width: width, body: body)
        if let known = cached(key) { return known }
        let picture: Picture?
        switch source {
        case .mermaid(let text):
            picture = drawing(Core.pictures("themedDiagram", ["source": text, "paper": style.paper.argb, "accent": style.palette.primary.argb,
                                                              "width": width * style.display, "density": style.display, "body": body]), style)
        case .svg(let text):
            picture = svg(text, style, width, body)
        case .file(let asset):
            guard let data = asset.data() else { return nil }
            if asset.isSvg { picture = svg(String(decoding: data, as: UTF8.self), style, width, body) } else { picture = photo(data, style, width) }
        }
        guard let picture else { return nil }
        cache.setObject(picture, forKey: key as NSString, cost: picture.image.bytesPerRow * picture.image.height)
        keep(key, picture.natural)
        return picture
    }

    private static func drawing(_ out: [Core.Drawn?], _ style: ReadStyle) -> Picture? {
        out.first?.flatMap { $0 }.map { Picture($0.image, CGSize(width: $0.width / style.display, height: $0.height / style.display)) }
    }

    private static func svg(_ text: String, _ style: ReadStyle, _ width: CGFloat, _ body: CGFloat) -> Picture? {
        let room: [String: Any] = ["source": text, "width": width * style.display, "density": style.display, "body": body]
        if style.svgMode == "auto" || style.svgMode == "monochrome" {
            return drawing(Core.pictures("themedSvg", room.merging(["paper": style.paper.argb, "ink": style.ink.argb, "monochrome": style.svgMode == "monochrome"]) { $1 }), style)
        }
        guard let plain = drawing(Core.pictures("svg", room), style) else { return nil }
        return Picture(adapt(plain.image, style.svgMode, style) ?? plain.image, plain.natural)
    }

    private static func photo(_ data: Data, _ style: ReadStyle, _ width: CGFloat) -> Picture? {
        guard let natural = header(data), let file = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let shown = min(width, natural.width), side = max(shown, shown * natural.height / max(natural.width, 1)) * style.display
        let image = CGImageSourceCreateThumbnailAtIndex(file, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: min(side, 4096),
        ] as CFDictionary)
        guard let image else { return nil }
        return Picture(adapt(image, style.imageMode, style) ?? image, natural)
    }

    /// Whether pixels read as a diagram (Android's and GTK's `diagram_like`): mostly
    /// flat paper, a handful of colours, and almost no grey haze at thumbnail size,
    /// where a screenshot's small text and a photo's detail turn grey.
    private static func diagramLike(_ p: UnsafeBufferPointer<UInt8>, _ w: Int, _ h: Int) -> Bool {
        func luma(_ r: Int, _ g: Int, _ b: Int) -> Int { (r * 54 + g * 183 + b * 19) / 256 }
        func spread(_ r: Int, _ g: Int, _ b: Int) -> Int { max(r, g, b) - min(r, g, b) }
        /// Colour without its alpha, as Android's bitmaps give it.
        func pixel(_ i: Int) -> (Int, Int, Int, Int) {
            let a = Int(p[i + 3])
            guard a > 0 else { return (0, 0, 0, 0) }
            return (min(Int(p[i]) * 255 / a, 255), min(Int(p[i + 1]) * 255 / a, 255), min(Int(p[i + 2]) * 255 / a, 255), a)
        }
        var samples = 0, light = 0, dark = 0, opaque = 0
        var bins = [Int](repeating: 0, count: 4096)
        for y in stride(from: 0, to: h, by: max(h / 120, 1)) {
            for x in stride(from: 0, to: w, by: max(w / 120, 1)) {
                let (r, g, b, a) = pixel((y * w + x) * 4)
                samples += 1
                if a < 128 { light += 1; dark += 1; continue }
                opaque += 1
                if spread(r, g, b) <= 24 {
                    let tone = luma(r, g, b)
                    if tone >= 225 { light += 1 }
                    if tone < 40 { dark += 1 }
                }
                bins[(r >> 4) << 8 | (g >> 4) << 4 | b >> 4] += 1
            }
        }
        if Double(max(light, dark)) < 0.6 * Double(samples) { return false }
        if Double(bins.sorted().suffix(8).reduce(0, +)) < 0.85 * Double(opaque) { return false }
        // Box-filter to 160 columns over the paper and measure the grey.
        let columns = min(w, 160), rows = max(h * columns / w, 1), backdrop = light >= dark ? 255 : 0
        var cells = [Int](repeating: 0, count: columns * rows * 4)
        for y in 0..<h {
            let row = y * rows / h * columns
            for x in 0..<w {
                let i = (y * w + x) * 4, cell = (row + x * columns / w) * 4, clear = backdrop * (255 - Int(p[i + 3])) / 255
                for channel in 0..<3 { cells[cell + channel] += Int(p[i + channel]) + clear }
                cells[cell + 3] += 1
            }
        }
        var grey = 0
        for cell in stride(from: 0, to: cells.count, by: 4) where cells[cell + 3] > 0 {
            let n = cells[cell + 3]
            let (r, g, b) = (min(cells[cell] / n, 255), min(cells[cell + 1] / n, 255), min(cells[cell + 2] / n, 255))
            if 60...215 ~= luma(r, g, b), spread(r, g, b) <= 30 { grey += 1 }
        }
        return Double(grey) < 0.066 * Double(columns * rows)
    }

    /// Recolours neutral ink and paper for the theme, as Android's `adaptPicture`; nil leaves it as it is.
    static func adapt(_ image: CGImage, _ mode: String, _ style: ReadStyle, sure: Bool = false) -> CGImage? {
        if mode == "contrast" || mode == "original" || (mode == "invert-dark" && !style.palette.dark) { return nil }
        let w = image.width, h = image.height
        guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue), let base = context.data else { return nil }
        context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        let p = UnsafeMutableBufferPointer(start: base.assumingMemoryBound(to: UInt8.self), count: w * h * 4)
        if mode == "auto", !sure, !diagramLike(UnsafeBufferPointer(p), w, h) { return nil }
        let paper = style.paper, ink = style.ink
        for i in stride(from: 0, to: p.count, by: 4) where p[i + 3] > 0 {
            let a = Double(p[i + 3])
            let r = min(Double(p[i]) * 255 / a, 255), g = min(Double(p[i + 1]) * 255 / a, 255), b = min(Double(p[i + 2]) * 255 / a, 255)
            var out = (255 - r, 255 - g, 255 - b)
            if mode != "invert-dark" {
                let light = (0.299 * r + 0.587 * g + 0.114 * b) / 255
                let neutral = mode == "monochrome" ? 1 : min(max(1 - (max(r, g, b) - min(r, g, b)) / 64, 0), 1)
                func turned(_ c: Double, _ i: Double, _ p: Double) -> Double { c + ((i + (p - i) * light) * 255 - c) * neutral }
                out = (turned(r, ink.r, paper.r), turned(g, ink.g, paper.g), turned(b, ink.b, paper.b))
            }
            p[i] = UInt8(min(max(out.0, 0), 255) * a / 255); p[i + 1] = UInt8(min(max(out.1, 0), 255) * a / 255); p[i + 2] = UInt8(min(max(out.2, 0), 255) * a / 255)
        }
        return context.makeImage()
    }
}
