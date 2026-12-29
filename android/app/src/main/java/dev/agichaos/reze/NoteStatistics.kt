package dev.agichaos.reze

internal data class NoteStatistics(val words: Int, val characters: Int) {
    val minutes get() = (words + 199) / 200
}

/** The word and character counts every Reze app shows (`reze_document::outline::counts`). */
internal fun noteStatistics(source: String): NoteStatistics =
    SharedCore.counts(source).let { (words, characters) -> NoteStatistics(words, characters) }
