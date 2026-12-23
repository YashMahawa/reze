package dev.supermd.studio

import android.app.Application
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Installs real packages (it needs the network) and imports each at once, as a cell's Install button does. */
class PythonInstallTest {
    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val scope = CoroutineScope(Dispatchers.Main)

    private suspend fun run(code: String): JSONObject = PythonCellRunner.run(app, scope, code)

    @Test fun aPackageWorksInTheRunRightAfterItsInstall() = runBlocking {
        val start = System.currentTimeMillis()
        repeat(6) { round ->
            android.util.Log.i("PythonInstallTest", "round $round after ${System.currentTimeMillis() - start} ms")
            for ((name, module) in listOf("six" to "six", "attrs" to "attr")) {
                PythonCellRunner.packages(app, scope, "install", name)
                PythonCellRunner.packages(app, scope, "remove", name)
                assertEquals("$name $round", name, run("import $module").getString("missing").let { if (it == "attr") "attrs" else it })
                val installed = PythonCellRunner.packages(app, scope, "install", name)
                assertTrue("$name $round: $installed", installed.getBoolean("ok"))
                val used = run("import $module; print($module.__name__)")
                assertEquals("$name $round: $used", module, used.getString("stdout").trim())
            }
        }
    }

    @Test fun aPlotRunsWithoutAWarning() = runBlocking {
        val installed = PythonCellRunner.packages(app, scope, "install", "matplotlib")
        assertTrue("$installed", installed.getBoolean("ok"))
        val result = run("import matplotlib.pyplot as plt\nplt.plot([1, 2], [3, 4])\nplt.plot([1, 2], [4, 4], color='#ff0000')\nplt.show()")
        assertEquals("$result".take(2000), "", result.getString("stderr"))
        val svg = String(android.util.Base64.decode(result.getJSONArray("images").getString(0).substringAfter(','), 0))
        for (mark in listOf("#fefffe", "#1f77b5", "#ff0000")) assertTrue(mark, mark in svg)
    }
}
