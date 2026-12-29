package dev.agichaos.reze

import java.io.File

/**
 * Loads the shared Rust core (reze-core). Unit tests run on the computer, with
 * its build for this computer (`reze.core.path`, set by build.gradle.kts): a
 * copy each time, as Java loads one file in only one of Robolectric's sandboxes.
 */
internal object CoreLibrary {
    init {
        val host = System.getProperty("reze.core.path")
        if (host == null) System.loadLibrary("reze_core")
        else {
            val copy = File.createTempFile("reze-core", "." + File(host).extension).apply { deleteOnExit() }
            File(host).copyTo(copy, overwrite = true)
            System.load(copy.path)
        }
    }
    fun load() = Unit
}
