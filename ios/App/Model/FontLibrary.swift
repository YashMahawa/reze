import CoreText
import CryptoKit
import UIKit

/// Fonts the user added, kept in Reze's own folder and used by Read and PDF export.
enum FontLibrary {
    struct Kept: Codable {
        let file: String, families: [String]
        /// Set for the ones Reze offers: the name in its list, and the slanted half.
        var name: String?, italic: Bool?
        func holds(_ family: String) -> Bool { name == family || families.contains(family) }
    }
    /// The fonts Reze offers for download, the same list on Android.
    struct Offer: Decodable, Identifiable {
        struct File: Decodable { let path: String, size: Int, sha256: String }
        let name: String, kind: String, files: [File]
        var id: String { name }
        var size: Int { files.reduce(0) { $0 + $1.size } }
    }
    private struct Offers: Decodable { let base: String, fonts: [Offer] }
    private static let list = Bundle.main.url(forResource: "more", withExtension: "json").flatMap { try? JSONDecoder().decode(Offers.self, from: Data(contentsOf: $0)) }
    static var offers: [Offer] { list?.fonts ?? [] }
    static let folder: URL = {
        let dir = URL.applicationSupportDirectory.appending(path: "fonts")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }()
    private(set) static var kept: [Kept] = UserDefaults.standard.data(forKey: "fonts").flatMap { try? JSONDecoder().decode([Kept].self, from: $0) } ?? []
    static var families: [String] { Array(Set(kept.compactMap { $0.name ?? $0.families.first })).sorted() }

    /// The files of `family`: the upright one, and the drawn italic when there is one.
    static func files(_ family: String) -> (upright: URL, italic: URL?)? {
        let found = kept.filter { $0.holds(family) }
        guard let upright = found.first(where: { $0.italic != true }) else { return nil }
        return (folder.appending(path: upright.file), found.first { $0.italic == true }.map { folder.appending(path: $0.file) })
    }

    static func start() { for font in kept { CTFontManagerRegisterFontsForURL(folder.appending(path: font.file) as CFURL, .process, nil) } }

    static func add(_ url: URL) throws -> String {
        let reached = url.startAccessingSecurityScopedResource()
        defer { if reached { url.stopAccessingSecurityScopedResource() } }
        let ending = url.pathExtension.lowercased(), data = try Data(contentsOf: url)
        guard ["ttf", "otf"].contains(ending), !data.isEmpty, data.count <= 20_000_000 else { throw Core.Failure(message: String(localized: "Choose a TTF or OTF font under 20 MB")) }
        guard let names = Core.json("fontFamilies", blob: data) as? [String], let family = names.first else { throw Core.Failure(message: String(localized: "This file could not be read as a font")) }
        if kept.contains(where: { $0.families.contains(family) && (try? Data(contentsOf: folder.appending(path: $0.file))) == data }) { return family }
        guard kept.count(where: { $0.name == nil }) < 32 else { throw Core.Failure(message: String(localized: "Font library limit: 32 files")) }
        let file = "\(UUID().uuidString.lowercased()).\(ending)", place = folder.appending(path: file)
        try data.write(to: place, options: .atomic)
        CTFontManagerRegisterFontsForURL(place as CFURL, .process, nil)
        kept.append(Kept(file: file, families: names))
        write()
        return family
    }
    private static func write() {
        UserDefaults.standard.set(try? JSONEncoder().encode(kept), forKey: "fonts")
        Fonts.forget()
    }

    /// Fetches both halves of an offered font; a file that is not the one listed is refused.
    static func download(_ offer: Offer) async throws {
        guard let base = list?.base else { return }
        var made: [Kept] = []
        for (index, file) in offer.files.enumerated() {
            guard let url = URL(string: base + file.path) else { throw URLError(.badURL) }
            let (data, response) = try await URLSession.shared.data(from: url)
            guard (response as? HTTPURLResponse)?.statusCode == 200, data.count == file.size, SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() == file.sha256 else { throw Core.Failure(message: String(localized: "The font did not arrive whole. Try again.")) }
            let name = "\(file.sha256.prefix(32)).ttf", place = folder.appending(path: name)
            try data.write(to: place, options: .atomic)
            CTFontManagerRegisterFontsForURL(place as CFURL, .process, nil)
            made.append(Kept(file: name, families: Core.json("fontFamilies", blob: data) as? [String] ?? [offer.name], name: offer.name, italic: index > 0))
        }
        await MainActor.run {
            kept.removeAll { $0.name == offer.name }
            kept += made
            write()
        }
    }
    static func remove(_ family: String) {
        for font in kept where font.holds(family) {
            let place = folder.appending(path: font.file)
            CTFontManagerUnregisterFontsForURL(place as CFURL, .process, nil)
            try? FileManager.default.removeItem(at: place)
        }
        kept.removeAll { $0.holds(family) }
        write()
        if AppSettings.shared.font == family { AppSettings.shared.font = "Manrope" }
    }
    /// The name in the font's own file, by which the PDF engine finds it.
    static func pdfName(_ family: String) -> String { kept.first { $0.holds(family) && $0.italic != true }?.families.first ?? family }
    /// Gives an export the files of `family`, under the names the PDF engine looks for.
    static func stage(_ family: String, in assets: URL) {
        for font in kept where font.holds(family) { try? FileManager.default.copyItem(at: folder.appending(path: font.file), to: assets.appending(path: "__font_\(font.file)")) }
    }
}
