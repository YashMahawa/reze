import Accessibility
import ImageIO
import UIKit

/// A GIF, or another picture of several frames, playing in an image view. One
/// frame is held at a time, decoded at the size it shows, away from the main
/// thread, and only while the view is in a window.
final class Moving {
    private let file: CGImageSource, count: Int, pixels: CGFloat, dress: (CGImage) -> CGImage
    private let queue = DispatchQueue(label: "reze.frames", qos: .userInitiated)
    private weak var view: UIImageView?
    private var turn = 0, next = 0, left: Int

    /// `mode` and `style` recolour the frames as the still picture was. Nil for a picture that does not move.
    init?(_ data: Data, pixels: CGFloat, mode: String = "original", style: ReadStyle? = nil) {
        guard let file = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        count = CGImageSourceGetCount(file)
        let kind = CGImageSourceGetType(file) as String? ?? ""
        guard count > 1, ["com.compuserve.gif", "org.webmproject.webp", "public.png"].contains(kind) else { return nil }
        self.file = file
        self.pixels = pixels
        let about = CGImageSourceCopyProperties(file, nil) as? [CFString: Any], gif = about?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        // A GIF says how often it plays; none said is once, 0 is for ever.
        let loops = kind == "com.compuserve.gif" ? (gif?[kCGImagePropertyGIFLoopCount] as? Int).map { $0 == 0 ? 0 : $0 + 1 } ?? 1 : 0
        left = loops == 0 ? .max : loops
        if let style, let first = Moving.frame(file, 0, pixels), Pictures.adapt(first, mode, style) != nil {
            // Every frame as the first: some alone would read as photographs.
            dress = { Pictures.adapt($0, mode, style, sure: true) ?? $0 }
        } else { dress = { $0 } }
    }

    static var allowed: Bool { AppSettings.shared.motion && !UIAccessibility.isReduceMotionEnabled && AccessibilitySettings.animatedImagesEnabled }

    func play(in view: UIImageView) {
        self.view = view
        turn += 1
        show(turn, at: .now())
    }
    func stop() { turn += 1 }

    /// Decodes the next frame, shows it at its time, and goes on from there.
    private func show(_ mine: Int, at due: DispatchTime) {
        let index = next
        queue.async { [weak self] in
            guard let self, let image = Moving.frame(self.file, index, self.pixels).map(self.dress) else { return }
            let wait = Moving.delay(self.file, index)
            DispatchQueue.main.asyncAfter(deadline: max(due, .now())) { [weak self] in
                guard let self, self.turn == mine, let view = self.view, view.window != nil else { return }
                view.image = UIImage(cgImage: image)
                self.next = (index + 1) % self.count
                if self.next == 0 { if self.left != .max { self.left -= 1 }; if self.left <= 0 { return } }
                self.show(mine, at: max(due, .now() - 0.1) + wait)
            }
        }
    }

    private static func frame(_ file: CGImageSource, _ index: Int, _ pixels: CGFloat) -> CGImage? {
        CGImageSourceCreateThumbnailAtIndex(file, index, [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: min(pixels, 2048),
        ] as CFDictionary)
    }
    /// Seconds a frame stays; next to none means a tenth, as browsers have it.
    private static func delay(_ file: CGImageSource, _ index: Int) -> Double {
        let about = CGImageSourceCopyPropertiesAtIndex(file, index, nil) as? [CFString: Any]
        for (kind, exact, rounded) in [(kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
                                       (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
                                       (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime)] {
            guard let own = about?[kind] as? [CFString: Any] else { continue }
            let time = own[exact] as? Double ?? own[rounded] as? Double ?? 0
            return time < 0.011 ? 0.1 : time
        }
        return 0.1
    }
}
