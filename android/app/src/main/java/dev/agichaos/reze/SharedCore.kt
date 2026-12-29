package dev.agichaos.reze

/**
 * The document logic every Reze app shares, in Rust (`reze-core/document`,
 * bridged by `android_shared.rs`). Offsets are UTF-16; lists of paths and
 * titles are joined with [SEPARATOR], which no name holds.
 */
internal object SharedCore {
    init { CoreLibrary.load() }
    const val SEPARATOR = "\u0000"

    /** `{"more", "matches": [[line, column, start, end, snippet, matchStart, matchEnd]]}`, or `null` when it failed. */
    @JvmStatic external fun search(markdown: String, query: String, caseSensitive: Boolean, drawings: Boolean, limit: Int): String
    /** `[[title, level, offset]]`. */
    @JvmStatic external fun headings(markdown: String, limit: Int): String
    /** Where a link's `#fragment` points, or -1. */
    @JvmStatic external fun anchorOffset(markdown: String, fragment: String): Int
    /** Where a long formula in running text may break: `[[piece, end in tex], …]`. */
    @JvmStatic external fun mathPieces(tex: String): String
    /** A display formula to be broken onto lines [width] typesetting points wide. */
    @JvmStatic external fun wrappedTex(tex: String, width: Double): String
    /** The title a `#fragment` names, or -1. */
    @JvmStatic external fun headingNamed(titles: String, fragment: String): Int
    /** The regular expression that finds [term] as copied text pasted back. */
    @JvmStatic external fun pastedPattern(term: String): String?
    /** `[[start, end, fix]]`; none when neither the note nor, for want of a `lang:`, the device is in English. */
    @JvmStatic external fun grammar(note: String, deviceLanguage: String): String
    /** `[words, characters]`. */
    @JvmStatic external fun counts(note: String): IntArray
    /** Which of [paths] the [wanted] ones are: as written, else in any case, else with a note's extension. */
    @JvmStatic external fun notesAt(paths: String, wanted: String): IntArray
    /** Which of [paths] `[[query]]` may mean in a note in [folder] (null: in none), best first. */
    @JvmStatic external fun notesNamed(paths: String, query: String, folder: String?): IntArray
    /** A rename of [from] to [to] among [paths] (as they were before it), for [relink]; free it with [relinkerFree]. */
    @JvmStatic external fun relinker(paths: String, from: String, to: String): Long
    /** The note that was at [note] with its links following the rename, or null when none changes. */
    @JvmStatic external fun relink(relinker: Long, source: String, note: String): String?
    @JvmStatic external fun relinkerFree(relinker: Long)
    /** `[hue, chroma, tone]`. */
    @JvmStatic external fun hct(argb: Int): DoubleArray
    @JvmStatic external fun solve(hue: Double, chroma: Double, tone: Double): Int
    /** A seed's Material scheme, in [schemeOfRoles]' order. */
    @JvmStatic external fun seedRoles(hue: Double, chroma: Double, tone: Double, dark: Boolean): IntArray
    @JvmStatic external fun seedPrimaryTone(tone: Double, dark: Boolean): Double
}
