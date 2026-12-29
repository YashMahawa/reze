import Foundation

/// Makes an export's file: for the Export sheet, and for an agent's download.
enum Exporter {
    struct Work {
        let note: NoteDocument, markdown: String, format: String, name: String
        private var options: [String: Any]
        private let web: String, allowed: (String) -> Bool

        @MainActor init(_ note: NoteDocument, markdown: String, format: String, allowed: @escaping (String) -> Bool = { _ in true }) {
            let settings = AppSettings.shared
            (self.note, self.markdown, self.format, self.allowed, name) = (note, markdown, format, allowed, note.name)
            options = settings.pdf
            if let family = options["fontFamily"] as? String { options["fontFamily"] = FontLibrary.pdfName(family) }
            options["themeAccent"] = settings.palette(.light).primary.hex
            web = settings.webImages ? WebPictures.folder : ""
        }

        /// Off the main thread. The file sits in two folders of its own under the temporary one.
        func run() throws -> URL {
            let staged = FileManager.default.temporaryDirectory.appending(path: "export-\(UUID().uuidString)")
            let assets = staged.appending(path: "assets-in"), out = staged.appending(path: "out")
            do {
                try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
                try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
                if format == "pdf", let family = options["fontFamily"] as? String { FontLibrary.stage(family, in: assets) }
                if format == "pdf", !web.isEmpty { WebPictures.fetch(Core.json("imageSources", ["markdown": markdown]) as? [String] ?? []) }
                let paths = format == "md" ? [:] : note.stage(in: assets, allowed)
                let data: Data, ending: String
                switch format {
                case "pdf": (data, ending) = (try Core.call("exportPdf", ["markdown": markdown, "options": options, "assets": assets.path, "webImages": web]), "pdf")
                case "md": (data, ending) = (Data(markdown.utf8), "md")
                case "zip": (data, ending) = (try Core.call("exportObsidian", ["name": name, "markdown": markdown, "paths": paths]), "zip")
                default:
                    var held: [String: String] = [:]
                    for (target, kind) in paths { if let bytes = try? Data(contentsOf: URL(filePath: kind[1])), let url = Core.json("assetData", ["name": target], blob: bytes) as? String { held[target] = url } }
                    (data, ending) = (try Core.call("packNote", ["markdown": markdown, "assets": held, "compressed": true]), "reze")
                }
                let file = out.appending(path: "\(name).\(ending)")
                try data.write(to: file)
                try? FileManager.default.removeItem(at: assets)
                return file
            } catch { try? FileManager.default.removeItem(at: staged); throw error }
        }
    }
}
