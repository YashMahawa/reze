import UIKit

/// A `reze-chart` block: curves, and one slider for each parameter.
struct Chart {
    struct Slider { let name, label: String; let min, max, value: Double }
    let source: String
    let title: String
    let x, y: (Double, Double)
    let series: [(colour: Colour?, points: [CGPoint?])]
    let sliders: [Slider]

    init?(_ source: String, values: [String: Double] = [:]) {
        guard let json = Core.json("chart", ["source": source, "values": values]) as? [String: Any],
              let xs = json["x"] as? [Double], let ys = json["y"] as? [Double] else { return nil }
        self.source = source
        title = json["title"] as? String ?? ""
        x = (xs[0], xs[1])
        y = (ys[0], ys[1])
        series = (json["series"] as? [[String: Any]] ?? []).map { line in
            (Colour(hex: line["color"] as? String), (line["points"] as? [Any] ?? []).map { ($0 as? [Double]).map { CGPoint(x: $0[0], y: $0[1]) } })
        }
        sliders = (json["sliders"] as? [[String: Any]] ?? []).map {
            Slider(name: $0["name"] as? String ?? "", label: $0["label"] as? String ?? "", min: $0["min"] as? Double ?? 0, max: $0["max"] as? Double ?? 1, value: $0["value"] as? Double ?? 0)
        }
    }

    func nodes(_ style: ReadStyle, _ width: CGFloat) -> ([Node], CGFloat) {
        let layout = Layout(style: style, width: width - 32)
        var children: [Node] = [], y: CGFloat = 16
        if !title.isEmpty {
            let words = layout.paragraph([ReadRun(text: title, kind: "text", marks: 0)], weight: 700, leading: 1.4, at: 16, y)
            children.append(words)
            y = words.frame.maxY
        }
        y += 8
        let top = y
        let height = 220 + CGFloat(sliders.count) * 62
        children.append(LiveNode(CGRect(x: 16, y: top, width: width - 32, height: height)) { _ in ChartView(self, style) })
        y += height + 16
        return ([BoxNode(CGRect(x: 0, y: 0, width: width, height: y), fill: style.palette.container,
                         stroke: style.palette.surface == .black ? style.palette.outlineVariant : nil, radius: 16, children)], y + 12)
    }
}

final class ChartView: UIView {
    private var chart: Chart
    private let style: ReadStyle
    private let plot = PlotView()
    private var labels: [UILabel] = [], bars: [UISlider] = []

    init(_ chart: Chart, _ style: ReadStyle) {
        self.chart = chart
        self.style = style
        super.init(frame: .zero)
        plot.isOpaque = false
        plot.clipsToBounds = true
        plot.contentMode = .redraw
        plot.isAccessibilityElement = true
        plot.accessibilityLabel = chart.title
        addSubview(plot)
        for (index, slider) in chart.sliders.enumerated() {
            let label = UILabel()
            label.font = Fonts.ui(style.font, style.size * 0.9)
            label.textColor = style.palette.muted.ui
            let bar = UISlider()
            bar.minimumValue = Float(slider.min)
            bar.maximumValue = Float(slider.max)
            bar.value = Float(slider.value)
            bar.minimumTrackTintColor = style.palette.primary.ui
            bar.accessibilityLabel = slider.label
            bar.tag = index
            bar.addTarget(self, action: #selector(moved), for: .valueChanged)
            addSubview(label)
            addSubview(bar)
            labels.append(label)
            bars.append(bar)
        }
        show()
    }
    required init?(coder: NSCoder) { fatalError() }

    @objc private func moved() {
        let values = Dictionary(zip(chart.sliders.map(\.name), bars.map { Double($0.value) })) { $1 }
        if let next = Chart(chart.source, values: values) { chart = next }
        show()
    }
    private func show() {
        for (index, slider) in chart.sliders.enumerated() where index < labels.count { labels[index].text = "\(slider.label) = \(String(format: "%.2f", bars[index].value))" }
        plot.show(chart, style)
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        plot.frame = CGRect(x: 0, y: 0, width: bounds.width, height: 220)
        for index in bars.indices {
            let y = 228 + CGFloat(index) * 62
            labels[index].frame = CGRect(x: 0, y: y, width: bounds.width, height: 20)
            bars[index].frame = CGRect(x: 0, y: y + 20, width: bounds.width, height: 34)
        }
    }

    private final class PlotView: UIView, Magnified {
        func magnify(_ page: ReadPage) { contentScaleFactor = pixels(page); setNeedsDisplay() }
        private var chart: Chart?, style: ReadStyle?
        func show(_ chart: Chart, _ style: ReadStyle) { self.chart = chart; self.style = style; setNeedsDisplay() }
        override func draw(_ rect: CGRect) {
            guard let chart, let palette = style?.palette else { return }
            func place(_ p: CGPoint) -> CGPoint {
                CGPoint(x: (p.x - chart.x.0) / (chart.x.1 - chart.x.0) * bounds.width, y: bounds.height - (p.y - chart.y.0) / max(chart.y.1 - chart.y.0, 1e-12) * bounds.height)
            }
            let zero = place(.zero), axes = UIBezierPath()
            if chart.y.0 < 0, chart.y.1 > 0 { axes.move(to: CGPoint(x: 0, y: zero.y)); axes.addLine(to: CGPoint(x: bounds.width, y: zero.y)) }
            if chart.x.0 < 0, chart.x.1 > 0 { axes.move(to: CGPoint(x: zero.x, y: 0)); axes.addLine(to: CGPoint(x: zero.x, y: bounds.height)) }
            palette.outline.ui.setStroke()
            axes.stroke()
            let colours = [palette.primary, palette.tertiary, palette.secondary, palette.error]
            for (index, line) in chart.series.enumerated() {
                let path = UIBezierPath()
                var open = false
                for point in line.points {
                    guard let point else { open = false; continue }
                    if open { path.addLine(to: place(point)) } else { path.move(to: place(point)) }
                    open = true
                }
                path.lineWidth = 2.5
                path.lineJoinStyle = .round
                (line.colour ?? colours[index % colours.count]).ui.setStroke()
                path.stroke()
            }
        }
    }
}
