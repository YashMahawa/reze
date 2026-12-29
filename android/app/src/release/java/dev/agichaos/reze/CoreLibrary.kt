package dev.agichaos.reze

/** Loads the shared Rust core (reze-core). */
internal object CoreLibrary {
    init { System.loadLibrary("reze_core") }
    fun load() = Unit
}
