package dev.agichaos.reze

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.LifecycleResumeEffect
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeView
import com.journeyapps.barcodescanner.CameraPreview
import com.journeyapps.barcodescanner.DefaultDecoderFactory

private const val FRAME_MARGIN = 0.10

@Composable
internal fun PairingScanner(onDismiss: () -> Unit, onFile: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    fun allowed() = context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
    var permission by remember { mutableStateOf<Boolean?>(if (allowed()) true else null) }
    var failed by remember { mutableStateOf(false) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { permission = it }
    LaunchedEffect(Unit) {
        if (permission == null) request.launch(Manifest.permission.CAMERA)
    }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        PairingScanPanel(failed || permission == false, onDismiss, onFile) {
            if (permission == true) {
                val scanner = remember {
                    BarcodeView(context).apply {
                        setUseTextureView(true)
                        marginFraction = FRAME_MARGIN
                        decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
                    }
                }
                val result by rememberUpdatedState(onCode)
                var delivered by remember { mutableStateOf(false) }
                DisposableEffect(scanner) {
                    var attached = true
                    scanner.addStateListener(object : CameraPreview.StateListener {
                        override fun cameraError(error: Exception) { if (attached) failed = true }
                        override fun previewSized() {}
                        override fun previewStarted() {}
                        override fun previewStopped() {}
                        override fun cameraClosed() {}
                    })
                    onDispose { attached = false }
                }
                AndroidView(factory = { scanner }, modifier = Modifier.fillMaxSize())
                LifecycleResumeEffect(scanner) {
                    if (!allowed()) permission = false
                    else if (!delivered) {
                        scanner.decodeSingle { code ->
                            if (!delivered) {
                                delivered = true
                                result(code.text)
                            }
                        }
                        scanner.resume()
                    }
                    onPauseOrDispose {
                        scanner.stopDecoding()
                        scanner.pause()
                    }
                }
            } else CircularProgressIndicator()
        }
    }
}

@Composable
@OptIn(ExperimentalLayoutApi::class)
internal fun PairingScanPanel(
    unavailable: Boolean,
    onDismiss: () -> Unit,
    onFile: () -> Unit,
    preview: @Composable BoxScope.() -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    BoxWithConstraints(Modifier.padding(16.dp), contentAlignment = Alignment.Center) {
        val horizontal = !unavailable && maxWidth >= 500.dp && maxHeight < 500.dp
        val edge = minOf(if (horizontal) maxWidth * 0.43f else maxWidth - 40.dp, maxHeight - 40.dp, 316.dp)
        val camera: @Composable () -> Unit = {
            Box(Modifier.size(edge).testTag("pairing-camera").clip(RoundedCornerShape(24.dp))
                .background(Color(0xff17171c)), contentAlignment = Alignment.Center) {
                preview()
                ScanGuide()
            }
        }
        val instructions: @Composable () -> Unit = {
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Rounded.QrCodeScanner, null,
                    Modifier.size(52.dp).background(colors.primaryContainer, CircleShape).padding(12.dp),
                    tint = colors.onPrimaryContainer)
                Text(stringResource(R.string.scan_pairing), style = MaterialTheme.typography.headlineSmall,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                Text(stringResource(if (unavailable) R.string.scan_unavailable else R.string.scan_guide),
                    style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            }
        }
        val actions: @Composable () -> Unit = {
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
                FilledTonalButton(onClick = onFile) { Text(stringResource(R.string.open_file)) }
            }
        }
        Surface(shape = RoundedCornerShape(32.dp), color = colors.surfaceContainerHigh,
            modifier = Modifier.widthIn(max = if (horizontal) 700.dp else 356.dp).fillMaxWidth()) {
            if (horizontal) {
                Row(Modifier.padding(20.dp), horizontalArrangement = Arrangement.spacedBy(20.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    camera()
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(16.dp)) { instructions(); actions() }
                }
            } else {
                Column(Modifier.verticalScroll(rememberScrollState()).padding(20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    instructions()
                    if (!unavailable) camera()
                    actions()
                }
            }
        }
    }
}

@Composable
private fun ScanGuide() {
    Canvas(Modifier.fillMaxSize()) {
        // The square preview and ZXing use the same inset, including after rotation.
        val inset = (size.minDimension * FRAME_MARGIN).toFloat()
        val arm = size.minDimension * 0.1f
        val radius = arm * 0.55f
        repeat(4) { turn ->
            rotate(90f * turn) {
                drawRect(Color.Black.copy(alpha = 0.42f), size = Size(size.width - inset, inset))
                for ((color, width) in listOf(Color.Black.copy(alpha = 0.32f) to 7.dp, Color.White to 4.dp)) {
                    drawArc(color, 180f, 90f, false, Offset(inset, inset), Size(radius * 2, radius * 2),
                        style = Stroke(width.toPx(), cap = StrokeCap.Round))
                    drawLine(color, Offset(inset + radius, inset), Offset(inset + arm, inset), width.toPx(), StrokeCap.Round)
                    drawLine(color, Offset(inset, inset + radius), Offset(inset, inset + arm), width.toPx(), StrokeCap.Round)
                }
            }
        }
    }
}
