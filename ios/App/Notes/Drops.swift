import UIKit
import UniformTypeIdentifiers

extension Notification.Name {
    /// Pictures dropped on the note on screen, as `[Drops.Picture]`.
    static let dropped = Notification.Name("reze.dropped")
}

/// Files dragged into Reze: notes open, pictures go into the note on screen.
enum Drops {
    struct Picture { let data: Data, name: String, ending: String }
    static let types: [UTType] = [.markdown, .rezeNote, .plainText, .image]

    @MainActor static func take(_ providers: [NSItemProvider], _ router: Router) {
        let notes = providers.filter { $0.registeredTypeIdentifiers.contains { id in UTType(id).map { $0.conforms(to: .markdown) || $0.conforms(to: .rezeNote) || $0.conforms(to: .plainText) } ?? false } }
        let pictures = providers.filter { one in !notes.contains { $0 === one } && one.hasItemConformingToTypeIdentifier(UTType.image.identifier) }
        for one in notes {
            guard let id = one.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) ?? false }) else { continue }
            let library = Library.shared
            one.loadInPlaceFileRepresentation(forTypeIdentifier: id) { url, here, _ in
                guard let url, Library.extensions.contains(url.pathExtension.lowercased()) else { return }
                if here { return DispatchQueue.main.async { router.open(library.openNote(url)) } }
                // Only a copy was given, which goes when this returns: keep one with the notes.
                let kept = Library.free(url.deletingPathExtension().lastPathComponent, url.pathExtension, in: library.root)
                guard (try? FileManager.default.copyItem(at: url, to: kept)) != nil else { return }
                DispatchQueue.main.async { library.refresh(); router.open(library.openNote(kept)) }
            }
        }
        guard !pictures.isEmpty else { return }
        Task { @MainActor in
            var out: [Picture] = []
            for one in pictures {
                let own = one.registeredTypeIdentifiers.compactMap(UTType.init).first { $0.conforms(to: .image) } ?? .image
                let data: Data? = await withCheckedContinuation { back in _ = one.loadDataRepresentation(forTypeIdentifier: own.identifier) { data, _ in back.resume(returning: data) } }
                if let data { out.append(shared(data, own.preferredFilenameExtension?.lowercased() ?? "jpg", (one.suggestedName as NSString?)?.deletingPathExtension ?? "image")) }
            }
            place(out, router)
        }
    }
    /// Into the note on screen, or a new one when none is open.
    @MainActor static func place(_ pictures: [Picture], _ router: Router) {
        guard !pictures.isEmpty else { return }
        let send = { NotificationCenter.default.post(name: .dropped, object: pictures, userInfo: ["router": router]) }
        if router.current != nil { return send() }
        router.open(Library.shared.newNote(portable: false))
        // The note's page listens once it is up.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7, execute: send)
    }
    /// A file another app gives to Reze: a note opens, a picture goes into the note.
    @MainActor static func open(_ url: URL, _ router: Router) {
        guard UTType(filenameExtension: url.pathExtension)?.conforms(to: .image) == true else { return router.open(Library.shared.openNote(url)) }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do { place([shared(try Data(contentsOf: url), url.pathExtension.lowercased(), url.deletingPathExtension().lastPathComponent)], router) } catch { Library.shared.message = error.localizedDescription }
        // "Open in" leaves a copy of its own; the note keeps its picture itself.
        if url.path.contains("/Documents/Inbox/") { try? FileManager.default.removeItem(at: url) }
    }
    /// A picture in a format every Reze opens: the camera's own does not open on the other platforms.
    static func shared(_ data: Data, _ ending: String, _ name: String) -> Picture {
        if !["png", "jpg", "jpeg", "gif", "webp", "svg"].contains(ending), let made = UIImage(data: data)?.jpegData(compressionQuality: 0.92) { return Picture(data: made, name: name, ending: "jpg") }
        return Picture(data: data, name: name, ending: ending == "jpeg" ? "jpg" : ending)
    }
}
