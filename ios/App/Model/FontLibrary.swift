import CoreText
import UIKit

/// Fonts the user added, kept in Reze's own folder and used by Read and PDF export.
enum FontLibrary {
    struct Kept: Codable { let file: String; let families: [String] }
    static let folder: URL = {
        let dir = URL.applicationSupportDirectory.appending(path: "fonts")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }()
    private(set) static var kept: [Kept] = UserDefaults.standard.data(forKey: "fonts").flatMap { try? JSONDecoder().decode([Kept].self, from: $0) } ?? []
    static var families: [String] { Array(Set(kept.flatMap(\.families))).sorted() }

    static func start() { for font in kept { CTFontManagerRegisterFontsForURL(folder.appending(path: font.file) as CFURL, .process, nil) } }

    static func add(_ url: URL) throws -> String {
        let reached = url.startAccessingSecurityScopedResource()
        defer { if reached { url.stopAccessingSecurityScopedResource() } }
        let ending = url.pathExtension.lowercased(), data = try Data(contentsOf: url)
        guard ["ttf", "otf"].contains(ending), !data.isEmpty, data.count <= 20_000_000 else { throw Core.Failure(message: String(localized: "Choose a TTF or OTF font under 20 MB")) }
        guard let names = Core.json("fontFamilies", blob: data) as? [String], let family = names.first else { throw Core.Failure(message: String(localized: "This file could not be read as a font")) }
        if kept.contains(where: { $0.families.contains(family) && (try? Data(contentsOf: folder.appending(path: $0.file))) == data }) { return family }
        guard kept.count < 32 else { throw Core.Failure(message: String(localized: "Font library limit: 32 files")) }
        let file = "\(UUID().uuidString.lowercased()).\(ending)", place = folder.appending(path: file)
        try data.write(to: place, options: .atomic)
        CTFontManagerRegisterFontsForURL(place as CFURL, .process, nil)
        kept.append(Kept(file: file, families: names))
        UserDefaults.standard.set(try? JSONEncoder().encode(kept), forKey: "fonts")
        return family
    }
    /// Gives an export the files of `family`, under the names the PDF engine looks for.
    static func stage(_ family: String, in assets: URL) {
        for font in kept where font.families.contains(family) { try? FileManager.default.copyItem(at: folder.appending(path: font.file), to: assets.appending(path: "__font_\(font.file)")) }
    }
}
