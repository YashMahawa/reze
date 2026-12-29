#if DEBUG
import UIKit

/// `-frames pt-per-second`: scrolls the note to its end and back, then zooms, and logs what each
/// frame cost the main thread, drawing and committing included.
final class FrameMeter: NSObject {
    static var shared: FrameMeter?
    static var on: Bool { shared != nil }
    static var asked: Double { UserDefaults.standard.double(forKey: "frames") }
    private weak var scroll: UIScrollView?
    private let name: String, speed: CGFloat, zoomed: (() -> Void)?
    private var link: CADisplayLink?, observer: CFRunLoopObserver?
    private var began = 0.0, busy: [Double] = [], place = 0.0, way: CGFloat = 1, last = 0.0, ends = 0.0
    private var turns = 0
    private var worst: [(Double, Int)] = []

    static func start(_ name: String, _ scroll: UIScrollView, zoomed: (() -> Void)? = nil) {
        guard shared == nil, asked > 0 else { return }
        shared = FrameMeter(name, scroll, zoomed)
    }
    private init(_ name: String, _ scroll: UIScrollView, _ zoomed: (() -> Void)?) {
        (self.name, self.scroll, self.zoomed, speed) = (name, scroll, zoomed, Self.asked)
        super.init()
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.run() }
    }
    private func run() {
        // After Core Animation's own turn, so its commit is counted.
        observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_100_000) { [weak self] _, _ in
            guard let self, self.began > 0 else { return }
            let took = (CACurrentMediaTime() - self.began) * 1000
            self.busy.append(took)
            if took > 8 { self.worst.append((took, Int(self.scroll?.contentOffset.y ?? 0))) }
            self.began = 0
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        link = CADisplayLink(target: self, selector: #selector(step))
        link?.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link?.add(to: .main, forMode: .common)
    }
    @objc private func step(_ link: CADisplayLink) {
        guard let scroll else { return }
        began = CACurrentMediaTime()
        // `-framesFlip y`: to and fro over one place, to look at what it costs.
        if let flip = UserDefaults.standard.string(forKey: "framesFlip").flatMap(Double.init) {
            turns += 1
            let leg = turns % 40
            scroll.contentOffset.y = flip + CGFloat(leg < 20 ? leg : 40 - leg) * speed / 120
            if turns == 720 { report("flip"); link.invalidate() }
            return
        }
        // The same distance each frame, as at 120 a second.
        let far = UserDefaults.standard.double(forKey: "framesFar")
        let end = min(scroll.contentSize.height + scroll.contentInset.bottom - scroll.bounds.height, far > 0 ? far : .infinity), top = -scroll.contentInset.top
        let next = scroll.contentOffset.y + way * speed / 120
        scroll.contentOffset.y = min(max(next, top), end)
        if way > 0, next >= end { report("down"); way = -1 } else if way < 0, next <= top { link.invalidate(); report("up"); zoom() }
    }
    private func report(_ part: String) {
        let sorted = busy.sorted(), n = max(sorted.count, 1)
        guard !sorted.isEmpty else { return }
        let line = String(format: "FRAMES %@ %@: %d frames, mean %.2f ms, p95 %.2f, p99 %.2f, max %.2f, over 8.3: %d, over 16.7: %d", name, part, n, busy.reduce(0, +) / Double(n),
                          sorted[n * 95 / 100], sorted[n * 99 / 100], sorted[n - 1], sorted.filter { $0 > 8.3 }.count, sorted.filter { $0 > 16.7 }.count)
        NSLog("%@ | worst %@", line, worst.sorted { $0.0 > $1.0 }.prefix(6).map { String(format: "%.0fms@%d", $0.0, $0.1) }.joined(separator: " "))
        NSLog("FRAMES %@ %@ tiles: %d ready, %d put off, %d drawn at once", name, part, TileLayer.counts[0], TileLayer.counts[1], TileLayer.counts[2])
        TileLayer.counts = [0, 0, 0]
        busy = []; worst = []
    }
    private func zoom() {
        guard let scroll, let zoomed else { return }
        scroll.contentOffset.y = min(3000, scroll.contentSize.height / 2)
        var times: [Double] = []
        for step in 1...40 {
            let t = CACurrentMediaTime()
            scroll.zoomScale = 1 + CGFloat(step) * 0.05
            scroll.layoutIfNeeded(); CATransaction.flush()
            times.append((CACurrentMediaTime() - t) * 1000)
        }
        let t = CACurrentMediaTime()
        zoomed(); CATransaction.flush()
        NSLog("FRAMES %@ zoom: mean %.2f ms, max %.2f, sharpening after it %.1f ms", name, times.reduce(0, +) / 40, times.max() ?? 0, (CACurrentMediaTime() - t) * 1000)
    }
}
#endif
