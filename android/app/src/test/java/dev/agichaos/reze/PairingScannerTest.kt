package dev.agichaos.reze

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "en-rUS-w360dp-h740dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PairingScannerTest {
    @get:Rule val rule = createComposeRule()

    @Test fun portrait() = checkPanel("portrait", false)

    @Test
    @Config(qualifiers = "en-rUS-w800dp-h360dp-land-xhdpi")
    fun landscape() = checkPanel("landscape", true)

    @Test fun unavailableCameraOffersFileAndCancel() = checkPanel("fallback", false, unavailable = true)

    private fun checkPanel(name: String, dark: Boolean, unavailable: Boolean = false) {
        var dismissed = 0
        var files = 0
        val code = QRCodeWriter().encode("Reze scanner layout test", BarcodeFormat.QR_CODE, 400, 400)
        val bitmap = Bitmap.createBitmap(IntArray(400 * 400) { if (code[it % 400, it / 400]) -16777216 else -1 },
            400, 400, Bitmap.Config.ARGB_8888).asImageBitmap()
        rule.setContent {
            MaterialTheme(colorScheme = seedColors(0xffb52528.toInt(), dark)) {
                Box(Modifier.fillMaxSize().background(Color(0xff565154)).testTag("screen"), contentAlignment = Alignment.Center) {
                    PairingScanPanel(unavailable, { dismissed++ }, { files++ }) {
                        Box(Modifier.fillMaxSize().background(Color(0xff7b858b)), contentAlignment = Alignment.Center) {
                            Image(bitmap, null, Modifier.fillMaxSize(0.63f))
                        }
                    }
                }
            }
        }
        val camera = rule.onNodeWithTag("pairing-camera")
        if (unavailable) camera.assertDoesNotExist() else {
            val box = camera.assertIsDisplayed().getUnclippedBoundsInRoot()
            assertEquals(box.right - box.left, box.bottom - box.top)
            camera.assertWidthIsAtLeast(200.dp)
            val title = rule.onNodeWithText("Scan pairing code").getUnclippedBoundsInRoot()
            if (dark) check(title.left > box.right) else check(title.bottom < box.top)
        }
        rule.onNodeWithText("Open file").assertIsDisplayed().performClick()
        rule.onNodeWithText("Cancel").assertIsDisplayed().performClick()
        rule.runOnIdle { assertEquals(1, files); assertEquals(1, dismissed) }
        System.getenv("REZE_SCANNER_SHOTS")?.let { dir ->
            val image = rule.onNodeWithTag("screen").captureToImage().asAndroidBitmap()
            File(dir, "$name.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
    }
}
