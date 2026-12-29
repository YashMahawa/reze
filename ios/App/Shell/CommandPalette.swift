import SwiftUI

/// Commands and notes by name, as ⌘P gives them on a keyboard.
struct CommandPalette: View {
    struct Entry: Identifiable { let id: String; let name: String; var detail = ""; let icon: String; var note = false; let run: () -> Void }
    let entries: [Entry]
    @State private var query = ""
    @State private var picked = 0
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    /// How well `words` fit; nil when a word's letters are not all there in order.
    static func score(_ words: [String], _ entry: Entry) -> Int? {
        let name = entry.name.lowercased(), all = Array(name + " " + entry.detail.lowercased())
        var score = 0
        for word in words {
            if let at = String(all).range(of: word) {
                score += name.hasPrefix(word) ? 100 : 70 - min(String(all).distance(from: String(all).startIndex, to: at.lowerBound), 30)
                continue
            }
            var from = 0
            for letter in word { guard let next = all[from...].firstIndex(of: letter) else { return nil }; from = next + 1 }
            score += max(26 - from, 1)
        }
        return score
    }
    private var found: [Entry] {
        let typed = query.trimmingCharacters(in: .whitespaces), only = typed.hasPrefix(">")
        let pool = only ? entries.filter { !$0.note } : entries
        let words = (only ? String(typed.dropFirst()) : typed).lowercased().split(separator: " ").map(String.init)
        guard !words.isEmpty else { return Array(pool.prefix(100)) }
        return pool.enumerated().compactMap { at, entry in Self.score(words, entry).map { ($0, at, entry) } }.sorted { ($0.0, -$0.1) > ($1.0, -$1.1) }.prefix(100).map(\.2)
    }
    private func run(_ entry: Entry) { dismiss(); DispatchQueue.main.async { entry.run() } }

    var body: some View {
        let found = found
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search commands and notes", text: $query).focused($focused).submitLabel(.go).autocorrectionDisabled().textInputAutocapitalization(.never)
                    .onSubmit { if found.indices.contains(picked) { run(found[picked]) } }
                    .onKeyPress(.downArrow) { picked = min(picked + 1, found.count - 1); return .handled }
                    .onKeyPress(.upArrow) { picked = max(picked - 1, 0); return .handled }
            }.font(.title3).padding(.horizontal, 18).frame(height: 56).glassEffect(.regular, in: .capsule).padding(16)
            ScrollViewReader { reader in
                List(Array(found.enumerated()), id: \.element.id) { index, entry in
                    Button { run(entry) } label: {
                        Label { VStack(alignment: .leading, spacing: 1) { Text(entry.name).foregroundStyle(.primary); if !entry.detail.isEmpty { Text(entry.detail).font(.footnote).foregroundStyle(.secondary).lineLimit(1) } } } icon: { Image(systemName: entry.icon).foregroundStyle(.tint) }
                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect)
                    }
                    .listRowBackground(RoundedRectangle(cornerRadius: 14).fill(.tint.opacity(index == picked ? 0.14 : 0)).padding(.horizontal, 10)).listRowSeparator(.hidden)
                }
                .listStyle(.plain).stretchy().scrollContentBackground(.hidden)
                .onChange(of: picked) { if found.indices.contains(picked) { reader.scrollTo(found[picked].id) } }
            }
            .overlay { if found.isEmpty { ContentUnavailableView.search(text: query) } }
        }
        .background(AppSettings.shared.ground.ignoresSafeArea()).onAppear { focused = true }.onChange(of: query) { picked = 0 }
        .presentationDetents([.medium, .large])
    }
}
