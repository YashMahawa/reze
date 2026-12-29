import CoreText
import XCTest
@testable import Reze

/// What the page shows: how blocks are grouped, laid out and coloured.
final class ReadTests: XCTestCase {
    static let palettes = ["red", "fuchsia", "marigold", "lagoon", "blueprint", "blue", "green", "violet"]
    static func palette(_ id: String = "red", _ mode: Palette.Mode = .light) -> Palette { Palette(theme: Palettes.file(id), accent: id, mode: mode) }
    private func rows(_ markdown: String, width: CGFloat = 360, _ change: (inout ReadStyle) -> Void = { _ in }) throws -> [Row] {
        var style = ReadStyle(palette: Self.palette())
        change(&style)
        return Layout(style: style, width: width).rows(ReadItem.group(try ReadBlock.parse(markdown)))
    }
    private func tables(_ items: [ReadItem]) -> [[ReadBlock]] { items.compactMap { if case .table(let rows) = $0 { rows } else { nil } } }

    func testNeighbouringTablesStayApart() throws {
        let items = ReadItem.group(try ReadBlock.parse("| A | B |\n|---|---|\n| 1 | 2 |\n\n| C |\n|---|\n| 3 |\n| 4 |\n"))
        XCTAssertEqual(tables(items).map(\.count), [2, 3])
        XCTAssertTrue(tables(items).allSatisfy { $0.filter(\.tableHeader).count == 1 && $0[0].tableHeader })
    }

    func testATablesHeadingRowHasItsOwnColour() {
        for id in Self.palettes {
            for mode in [Palette.Mode.light, .dark, .black] {
                let palette = Self.palette(id, mode)
                XCTAssertGreaterThan(palette.highest.contrast(palette.container), 1.08, "\(id) \(mode)")
                XCTAssertGreaterThanOrEqual(palette.text.contrast(palette.highest), 4.5, "\(id) \(mode)")
            }
        }
    }

    func testEveryPresetReads() {
        for id in Self.palettes {
            XCTAssertNotNil(Palettes.file(id), id)
            for mode in [Palette.Mode.light, .dark, .black] {
                let p = Self.palette(id, mode), name = "\(id) \(mode)"
                for ground in [p.surface, p.low, p.high] {
                    XCTAssertGreaterThanOrEqual(p.text.contrast(ground), 4.5, name)
                    XCTAssertGreaterThanOrEqual(p.muted.contrast(ground), 4.5, name)
                }
                XCTAssertGreaterThanOrEqual(p.link.contrast(p.surface), 4.5, name)
                XCTAssertGreaterThanOrEqual((p.heading ?? p.text).contrast(p.surface), 4.5, name)
                XCTAssertGreaterThanOrEqual(p.onPrimary.contrast(p.primary), 4.5, name)
                XCTAssertGreaterThanOrEqual(p.codeText.contrast(p.codeBody), 4.5, name)
                for ink in p.syntax { XCTAssertGreaterThanOrEqual(ink.contrast(p.codeBody), 4.5, name) }
            }
        }
    }

    func testALongFormulaBreaksAsWideAsTheWhole() throws {
        let tex = "a_1 x_1 + a_2 x_2 + a_3 x_3 = b_1 y_1 + c"
        let scale = Formulas.scale(16, 3)
        let parts = Formulas.pieces(tex, scale: scale, ink: "#000000")
        XCTAssertEqual(parts.count, 5)
        XCTAssertEqual(parts.last?.end, tex.utf16.count)
        XCTAssertEqual(parts.map(\.end), parts.map(\.end).sorted())
        let made = (parts.map(\.tex) + [tex]).map { Formulas.formula($0, display: false, scale: scale, ink: "#000000") }
        Formulas.prepare(made)
        let widths = try made.map { CGFloat(try XCTUnwrap($0.pixels).width) }
        // Each picture has half a point of margin on both sides.
        XCTAssertEqual(widths.dropLast().reduce(0, +) - 4 * scale, widths.last!, accuracy: 2 * scale)
        XCTAssertEqual(Formulas.pieces("E = mc^2", scale: scale, ink: "#000000").count, 1)
    }

    func testAWideEquationBreaksOnlyWhenAsked() throws {
        let note = "$$\ny[n] = b_0 x[n] + b_1 x[n-1] + b_2 x[n-2] + b_3 x[n-3] - a_1 y[n-1] - a_2 y[n-2]\n$$\n"
        let whole = try rows(note), broken = try rows(note) { $0.breakEquations = true }
        XCTAssertGreaterThan(broken[0].height, whole[0].height * 1.4)
        let box = try XCTUnwrap(broken[0].nodes.first)
        for (text, at) in box.texts(.zero) { XCTAssertLessThanOrEqual(at.x + text.frame.width, 361) }
    }

    func testNothingRunsOffTheColumn() throws {
        let note = try String(contentsOf: XCTUnwrap(Bundle.main.url(forResource: "Welcome", withExtension: "md", subdirectory: "welcome")), encoding: .utf8)
        for width in [280, 360, 700] as [CGFloat] {
            let made = try rows(note, width: width)
            XCTAssertGreaterThan(made.count, 5)
            for row in made {
                XCTAssertGreaterThanOrEqual(row.height, 0)
                for node in row.nodes { XCTAssertLessThanOrEqual(node.frame.maxX, width + 1, "\(row.item) at \(width)") }
            }
        }
    }

    func testATallFormulaGrowsOnlyItsOwnLine() throws {
        let note = "- Once the reverse voltage reaches the sharp breakdown voltage it stays constant, up to a safe current of $\\dfrac{P_{max}}{V_Z}$ (limited by the power rating of the diode), even as the current changes a lot.\n"
        for font in ["", "serif"] {
            let row = try XCTUnwrap(rows(note, { if !font.isEmpty { $0.font = font } }).first)
            let text = try XCTUnwrap(row.nodes.compactMap { $0 as? TextNode }.max { $0.block.lines.count < $1.block.lines.count })
            let heights = text.block.lines.map(\.height), plain = try XCTUnwrap(heights.min())
            XCTAssertGreaterThanOrEqual(heights.count, 4)
            XCTAssertEqual(heights.filter { $0 > plain + 0.5 }.count, 1, "\(heights)")
            // Nothing drawn in a line reaches into the next one.
            for line in text.block.lines {
                var up: CGFloat = 0, down: CGFloat = 0
                _ = CTLineGetTypographicBounds(line.line, &up, &down, nil)
                XCTAssertGreaterThanOrEqual(line.baseline - up, line.top - 0.01)
                XCTAssertLessThanOrEqual(line.baseline + down, line.top + line.height + 0.01)
            }
        }
    }

    func testABulletStandsOnItsFirstLine() throws {
        // How far a bullet stands from its words, the same with a tall formula beside it.
        func apart(_ note: String) throws -> CGFloat {
            let texts = try XCTUnwrap(rows(note).first).nodes.compactMap { $0 as? TextNode }
            XCTAssertEqual(texts.count, 2)
            let bases = texts.compactMap { node in node.block.lines.first.map { node.frame.minY + $0.baseline } }
            return bases[1] - bases[0]
        }
        XCTAssertEqual(try apart("- $\\dfrac{a}{b}$ is a ratio\n"), try apart("- a ratio\n"), accuracy: 0.5)
    }

    func testATableCopiesWhole() throws {
        let wide = "| One | Two | Three | Four |\n|---|---|---|---|\n| $a_1 x_1 + b_1 y_1 + c_1$ | $a_1 x_1 + b_1 y_1 + c_1$ | $a_1 x_1 + b_1 y_1 + c_1$ | words |\n"
        let table = try XCTUnwrap(rows(wide)[0].nodes.first as? TableNode)
        XCTAssertGreaterThan(table.content.width, table.frame.width)
        XCTAssertEqual(table.picture().size.width, table.content.width + 32, accuracy: 1)
    }
}
