import CoreGraphics
import CoreText
import Foundation
import RezeCore

/// Reze's shared Rust core: the same functions the Android and desktop apps use.
/// Every call may run on any thread. Offsets are UTF-16, as `NSString`'s.
enum Core {
    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// Runs one operation and hands back its bytes (JSON, or packed pixels).
    static func call(_ op: String, _ request: [String: Any] = [:], blob: Data? = nil) throws -> Data {
        var request = request
        request["op"] = op
        let json = try JSONSerialization.data(withJSONObject: request)
        var length = 0
        let answer: UnsafeMutablePointer<UInt8>? = json.withUnsafeBytes { input in
            let start = input.bindMemory(to: UInt8.self).baseAddress!
            if let blob, !blob.isEmpty {
                return blob.withUnsafeBytes { reze_call(start, input.count, $0.bindMemory(to: UInt8.self).baseAddress, $0.count, &length) }
            }
            // An empty file is a file still: any address with no bytes to read.
            return reze_call(start, input.count, blob == nil ? nil : start, 0, &length)
        }
        guard let answer else { throw Failure(message: "No answer") }
        let size = length
        let data = Data(bytesNoCopy: answer, count: size, deallocator: .custom { bytes, _ in
            reze_free(bytes.assumingMemoryBound(to: UInt8.self), size)
        })
        if data.first == 0xff { throw Failure(message: String(decoding: data.dropFirst(), as: UTF8.self)) }
        return data
    }

    static func json(_ op: String, _ request: [String: Any] = [:], blob: Data? = nil) -> Any? {
        guard let data = try? call(op, request, blob: blob) else { return nil }
        let value = try? JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed)
        return value is NSNull ? nil : value
    }

    /// An editing transform (`edit_json`), as every Reze editor uses.
    static func edit(_ op: String, _ request: [String: Any] = [:]) -> Any? {
        var request = request
        request["op"] = op
        return json("edit", ["request": request])
    }

    /// A picture the core drew: its pixels, and for a formula its baseline from the top.
    struct Drawn {
        let image: CGImage
        let baseline: CGFloat
        var width: CGFloat { CGFloat(image.width) }
        var height: CGFloat { CGFloat(image.height) }
        var bytes: Int { image.width * image.height * 4 }
    }

    static func pictures(_ op: String, _ request: [String: Any]) -> [Drawn?] {
        guard let data = try? call(op, request) else { return [] }
        var out: [Drawn?] = []
        var at = 0
        func word() -> UInt32 {
            defer { at += 4 }
            return data[at..<at + 4].reduce(0) { $0 << 8 | UInt32($1) }
        }
        while at + 12 <= data.count {
            let width = Int(word()), height = Int(word())
            let baseline = CGFloat(Float(bitPattern: word()))
            let size = width * height * 4
            guard size > 0, at + size <= data.count else { out.append(nil); continue }
            // One picture keeps the core's own memory; several each take their part.
            let pixels = data.count == 12 + size ? data[at...] : Data(data[at..<at + size])
            at += size
            let image = CGDataProvider(data: pixels as CFData).flatMap {
                CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                        provider: $0, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
            }
            out.append(image.map { Drawn(image: $0, baseline: baseline) })
        }
        return out
    }

    /// Gives the core the system's fonts, for the scripts its own lack. Once, before the first drawing.
    static func start() {
        FontLibrary.start()
        let names = ["Kohinoor Devanagari", "Kohinoor Bangla", "Kohinoor Gujarati", "Kohinoor Telugu", "Tamil Sangam MN", "Gurmukhi MN",
                     "Kannada Sangam MN", "Malayalam Sangam MN", "Geeza Pro", "PingFang SC", "Hiragino Sans", "Apple SD Gothic Neo",
                     "Thonburi", "Arial Hebrew"]
        let paths = names.compactMap { name -> String? in
            let font = CTFontCreateWithName(name as CFString, 12, nil)
            return (CTFontCopyAttribute(font, kCTFontURLAttribute) as? URL)?.path
        }
        _ = json("fonts", ["paths": Array(Set(paths)).sorted()])
    }
}
