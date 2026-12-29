import XCTest
@testable import Reze

/// Updates, refresh reminders, drafts and files.
final class ModelTests: XCTestCase {
    func testNewerVersions() {
        let order = ["1.0.2-alpha.1", "1.0.2-beta.1", "1.0.2-beta.10", "1.0.2-rc.1", "1.0.2", "1.0.10", "1.1.0", "2.0.0"]
        for (at, version) in order.enumerated() {
            for (other, than) in order.enumerated() { XCTAssertEqual(Updates.newer(version, than: than), at > other, "\(version) \(than)") }
        }
        for odd in ["", "1.0", "v1.0.3", "1.0.3-nightly", "1.0.3/../x", "99999999999.0.0"] { XCTAssertFalse(Updates.newer(odd, than: "1.0.2"), odd) }
    }

    func testRemindersComeADayAndEightHoursBefore() {
        let now = Date(timeIntervalSince1970: 1_800_000_000), hour = 3600.0
        XCTAssertEqual(Expiry.reminders(before: now + 100 * hour, now: now).map { $0.at.timeIntervalSince(now) / hour }, [76, 92])
        XCTAssertEqual(Expiry.reminders(before: now + 20 * hour, now: now).map(\.hours), [8])
        XCTAssertTrue(Expiry.reminders(before: now + 5 * hour, now: now).isEmpty)
        XCTAssertTrue(Expiry.reminders(before: now - hour, now: now).isEmpty)
    }

    func testADraftComesBackToItsNote() {
        let note = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).md")
        XCTAssertNil(Drafts.kept(note))
        Drafts.keep(note, "नमस्ते 👋")
        XCTAssertEqual(Drafts.kept(note), "नमस्ते 👋")
        XCTAssertNil(Drafts.kept(note.deletingLastPathComponent().appending(path: "other.md")))
        Drafts.clear(note)
        XCTAssertNil(Drafts.kept(note))
    }

    func testANewNameNeverTakesAFilesPlace() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        for expected in ["Note.md", "Note 2.md", "Note 3.md"] {
            let url = Library.free("Note", "md", in: folder)
            XCTAssertEqual(url.lastPathComponent, expected)
            try Data().write(to: url)
        }
    }

    func testAPortableNoteKeepsItsWordsAndPictures() throws {
        let square = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2)).image { $0.fill(CGRect(x: 0, y: 0, width: 2, height: 2)) }
        let picture = try XCTUnwrap(Core.json("assetData", ["name": "assets/a.png"], blob: square.pngData()) as? String)
        let packed = try Core.call("packNote", ["markdown": "# नमस्ते\n![](assets/a.png)", "assets": ["assets/a.png": picture], "compressed": true])
        let note = try XCTUnwrap(Core.json("openNote", ["extension": "reze"], blob: packed) as? [String: Any])
        XCTAssertEqual(note["markdown"] as? String, "# नमस्ते\n![](assets/a.png)")
        XCTAssertEqual((note["assets"] as? [String: Any])?.count, 1)
    }

    func testThePaletteFindsByLettersInOrder() {
        func entry(_ name: String) -> CommandPalette.Entry { .init(id: name, name: name, icon: "", run: {}) }
        XCTAssertNotNil(CommandPalette.score(["exp"], entry("Export as PDF")))
        XCTAssertNotNil(CommandPalette.score(["epdf"], entry("Export as PDF")))
        XCTAssertNil(CommandPalette.score(["xyz"], entry("Export as PDF")))
        XCTAssertGreaterThan(CommandPalette.score(["exp"], entry("Export"))!, CommandPalette.score(["exp"], entry("An export"))!)
    }
}
