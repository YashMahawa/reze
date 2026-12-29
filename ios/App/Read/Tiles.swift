import UIKit

/// Words drawn ahead of the scroll. The blocks for a screen or so above and below stand
/// ready as pictures, made off the main thread; the graphics chip only has to move them.
/// Those far behind are let go.
final class Tiles {
    struct Tile { let image: CGImage, scale: CGFloat, part: CGRect }
    private static let lock = NSLock()
    private static let queue = DispatchQueue(label: "reze.tiles", qos: .userInitiated)
    private var held: [ObjectIdentifier: TextNode] = [:]
    private var asked = 0
    private var watch: NSObjectProtocol?

    init() {
        watch = NotificationCenter.default.addObserver(forName: UIApplication.didReceiveMemoryWarningNotification, object: nil, queue: .main) { [weak self] _ in self?.keep(1) { [] } }
    }
    deinit { if let watch { NotificationCenter.default.removeObserver(watch) } }

    static func ready(_ node: TextNode) -> Tile? { lock.lock(); defer { lock.unlock() }; return node.tile }
    private static func set(_ node: TextNode, _ tile: Tile?) { lock.lock(); node.tile = tile; lock.unlock() }

    /// Holds tiles for these blocks and no others. `gather` runs off the main thread.
    func keep(_ scale: CGFloat, _ gather: @escaping () -> [TextNode]) {
        asked += 1
        let turn = asked
        Self.queue.async { [self] in
            let wanted = gather(), names = Set(wanted.map(ObjectIdentifier.init))
            for (name, node) in held where !names.contains(name) { Self.set(node, nil); held[name] = nil }
            for node in wanted { held[ObjectIdentifier(node)] = node }
            let missing = wanted.filter { Self.ready($0)?.scale != scale }
            DispatchQueue.concurrentPerform(iterations: missing.count) { index in
                // A fast scroll is already asking for others.
                guard self.newest(turn) else { return }
                if let tile = Self.draw(missing[index].block, scale, sharp: [:]) { Self.set(missing[index], tile) }
            }
        }
    }
    private func newest(_ turn: Int) -> Bool { asked - turn < 3 }

    /// Room for what stands past a block's box, as `TextView` leaves it.
    static let edge: CGFloat = 4
    static func draw(_ block: TextBlock, _ scale: CGFloat, sharp: [String: Core.Drawn]) -> Tile? {
        let size = CGSize(width: block.size.width + edge * 2, height: block.size.height + edge * 2)
        let wide = Int((size.width * scale).rounded(.up)), tall = Int((size.height * scale).rounded(.up))
        guard wide > 0, tall > 0, wide * tall < 16_000_000,
              let context = CGContext(data: nil, width: wide, height: tall, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return nil }
        context.translateBy(x: 0, y: CGFloat(tall))
        context.scaleBy(x: scale, y: -scale)
        context.translateBy(x: edge, y: edge)
        guard block.draw(in: context, sharp: sharp), let image = context.makeImage() else { return nil }
        // One pixel of the tile to one of the screen, though the box may end between two.
        return Tile(image: image, scale: scale, part: CGRect(x: 0, y: 0, width: size.width * scale / CGFloat(wide), height: size.height * scale / CGFloat(tall)))
    }
}

/// Shows a ready tile, or draws as any layer does.
final class TileLayer: CALayer {
    var tile: () -> Tiles.Tile? = { nil }
    /// Takes the drawing on for later, off the main thread, when nobody can see it yet.
    var later: () -> Bool = { false }
    #if DEBUG
    static var counts = [0, 0, 0]
    #endif
    override func display() {
        if let ready = tile() {
            contentsRect = ready.part
            contents = ready.image
            #if DEBUG
            Self.counts[0] += 1
            #endif
        } else if later() {
            #if DEBUG
            Self.counts[1] += 1
            #endif
        } else {
            #if DEBUG
            Self.counts[2] += 1
            #endif
            contentsRect = CGRect(x: 0, y: 0, width: 1, height: 1)
            super.display()
        }
    }
}
