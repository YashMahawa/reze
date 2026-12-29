import UIKit

/// One match on the read page.
struct ReadHit {
    let row: Int
    /// Where it is in the row, once laid out there.
    let rect: CGRect
    var text: TextNode?
    var range = NSRange()
    var picture: PictureNode?
    /// The step of a deck it is on.
    var step: Int?
    /// The fold that hides it.
    var fold: String?
}

extension StepsNode {
    /// The texts of a step's page.
    func texts(step: Int) -> [(TextNode, CGPoint)] { pages[step].nodes.flatMap { $0.texts(CGPoint(x: StepsNode.edge, y: headHeight)) } }
    var steps: Int { pages.count }
}

extension Node {
    /// Everything in it, itself first.
    var all: [Node] {
        switch self {
        case let box as BoxNode: [self] + box.children.flatMap(\.all)
        case let sideways as SidewaysNode: [self] + sideways.content.all
        case let steps as StepsNode: [self] + (0..<steps.steps).flatMap { steps.nodes(step: $0) }
        default: [self]
        }
    }
}
extension StepsNode { func nodes(step: Int) -> [Node] { pages[step].nodes.flatMap(\.all) } }

/// Words found in drawings: where each stands, as parts of the picture's size.
enum DrawingWords {
    static func find(_ source: Pictures.Source, _ pattern: FindPattern) -> [CGRect] {
        let svg: String? = switch source {
        case .svg(let text): text
        case .mermaid(let text): Core.json("themedDiagramSvg", ["source": text, "paper": 0xffffffff, "accent": 0xff444444]) as? String
        case .file(let asset): asset.isSvg ? asset.data().flatMap { String(data: $0, encoding: .utf8) } : nil
        }
        guard let svg, svg.contains("<text"), let found = Core.edit("svgFind", ["text": svg, "term": pattern.query, "case": pattern.matchCase, "word": pattern.wholeWord, "regex": pattern.regex]) as? [[Double]] else { return [] }
        return found.filter { $0.count == 4 }.map { CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) }
    }
}

extension TextNode {
    /// The matches in it; a formula counts as one.
    func matches(_ pattern: FindPattern) -> [NSRange] {
        var out = pattern.matches(block.text.string)
        block.text.enumerateAttribute(.math, in: NSRange(location: 0, length: block.text.length)) { value, range, _ in
            if let slot = value as? MathSlot, !pattern.matches(slot.formula.tex).isEmpty { out.append(range) }
        }
        return out.sorted { $0.location < $1.location }
    }
}
