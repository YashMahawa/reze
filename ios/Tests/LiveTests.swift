import XCTest
@testable import Reze

/// Live: the note's own characters, styled, with drawings in place of their source.
final class LiveTests: XCTestCase {
    private func build(_ source: String, caret: NSRange? = nil, asSource: Bool = false, folded: [Int] = []) -> LiveBuild {
        LiveBuilder().build(source, LiveLook(style: ReadStyle(palette: ReadTests.palette()), width: 340, source: asSource, caret: caret, folded: folded))
    }
    private func slots(_ build: LiveBuild) -> [NSRange] {
        var out: [NSRange] = []
        build.text.enumerateAttribute(.slot, in: NSRange(location: 0, length: build.text.length)) { slot, range, _ in if (slot as? LiveSlot)?.formula != nil { out.append(range) } }
        return out
    }

    func testTheTextIsNeverChanged() throws {
        let welcome = try String(contentsOf: XCTUnwrap(Bundle.main.url(forResource: "Welcome", withExtension: "md", subdirectory: "welcome")), encoding: .utf8)
        let odd = "# हिन्दी 👩‍👩‍👧\n\n- [ ] one\n\t- two\n\n> [!tip] T\n> x\n\n```py\n1\n```\n\n| a |\n|---|\n| $x$ |\n\n$$\nx\n$$\nend"
        for note in [welcome, odd, "", "\n", "$", "```", "| a |"] {
            XCTAssertEqual(build(note).text.string, note)
            XCTAssertEqual(build(note, asSource: true).text.string, note)
            for at in stride(from: 0, through: note.utf16.count, by: max(note.utf16.count / 12, 1)) {
                XCTAssertEqual(build(note, caret: NSRange(location: at, length: 0)).text.string, note)
            }
        }
    }

    func testALongFormulaStandsInPartsOverItsSource() {
        let note = "Sum $a_1 x_1 + a_2 x_2 + a_3 x_3 = b_1 y_1 + c$ here"
        let found = slots(build(note))
        XCTAssertEqual(found.count, 5)
        XCTAssertEqual(found.first?.location, 4)
        XCTAssertEqual(found.last.map(NSMaxRange), 4 + 43)
        for (a, b) in zip(found, found.dropFirst()) { XCTAssertEqual(NSMaxRange(a), b.location) }
        XCTAssertEqual(slots(build("A short $x = 1$ one")).count, 1)
    }

    func testTheCaretShowsTheWholeFormulasSource() {
        let note = "Sum $a_1 x_1 + a_2 x_2 + a_3 x_3 = b_1 y_1 + c$ here"
        XCTAssertEqual(slots(build(note, caret: NSRange(location: 12, length: 0))).count, 0)
    }

    func testSourceFolds() {
        let note = "# One\ntext\n\n# Two\n```\ncode\n```\nend" as NSString
        let regions = LiveBuilder.regions(note, [0, 6, 11, 12, 18, 22, 27, 31])
        XCTAssertEqual(regions[0], 1)
        XCTAssertEqual(regions[4], 6)
        XCTAssertEqual(regions[3], 7)
    }
}
