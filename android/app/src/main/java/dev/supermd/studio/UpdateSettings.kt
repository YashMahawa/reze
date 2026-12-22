package dev.supermd.studio

import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.agichaos.reze.BuildConfig
import dev.agichaos.reze.R
import kotlinx.coroutines.launch

/** Settings › About & updates: the whole in-app update, from check to install. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable internal fun UpdateSettings(model: StudioViewModel, activity: MainActivity) {
    val updates = model.updates
    val update by updates.state.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val couldNotOpen = stringResource(R.string.could_not_open_installer)

    fun install() {
        scope.launch {
            runCatching { updates.install(activity) }.onFailure { model.fail(it.message ?: couldNotOpen) }
        }
    }
    // Back from "Install unknown apps": carry on when it was allowed.
    val installPermission = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (updates.installPermissionIntent() == null) install() else updates.installPermissionNeeded()
    }
    val storagePermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) scope.launch { updates.saveToDownloads() } else updates.storagePermissionDenied()
    }

    Text(stringResource(R.string.app_version, BuildConfig.VERSION_NAME), style = MaterialTheme.typography.titleMedium)
    Text(stringResource(R.string.copyright), style = MaterialTheme.typography.bodySmall)
    SwitchRow(stringResource(R.string.check_on_open), update.checkOnOpen) { updates.preference(checkOnOpen = it) }
    SwitchRow(stringResource(R.string.auto_download), update.automatic) { updates.preference(automatic = it) }
    Text(stringResource(R.string.updates_desc), color = MaterialTheme.colorScheme.onSurfaceVariant)

    if (update.status.isNotBlank() || update.downloading || update.paused) {
        Surface(shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.surfaceContainerHighest, modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (update.downloading || update.paused) {
                    Text(
                        stringResource(if (update.paused) R.string.update_paused_percent else R.string.update_downloading_percent, update.percent),
                        style = MaterialTheme.typography.headlineSmallEmphasized,
                    )
                    val fraction = { update.percent / 100f }
                    // The wave shows movement; a paused bar lies flat.
                    if (update.downloading) LinearWavyProgressIndicator(progress = fraction, modifier = Modifier.fillMaxWidth())
                    else LinearWavyProgressIndicator(progress = fraction, amplitude = { 0f }, modifier = Modifier.fillMaxWidth())
                } else if (update.checking) {
                    LinearWavyProgressIndicator(Modifier.fillMaxWidth())
                }
                if (update.status.isNotBlank()) Text(update.status, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
            }
        }
    }

    // The one thing to do next, full width.
    when {
        update.downloading -> UpdateAction(R.string.pause_download, Icons.Rounded.Pause) { updates.pause() }
        update.ready -> UpdateAction(R.string.install_update, Icons.Rounded.InstallMobile, !update.busy) {
            val intent = updates.installPermissionIntent()
            if (intent == null) install()
            else runCatching { installPermission.launch(intent) }.onFailure { model.fail(it.message ?: couldNotOpen) }
        }
        update.paused -> UpdateAction(R.string.resume_download, Icons.Rounded.PlayArrow, !update.busy) { updates.startDownload() }
        update.version != null -> UpdateAction(R.string.download_update, Icons.Rounded.Download, !update.busy) { updates.startDownload() }
    }
    FilledTonalButton(onClick = { updates.startCheck() }, enabled = !update.busy, shapes = ButtonDefaults.shapes(), modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        ButtonContent(R.string.check_for_updates, Icons.Rounded.Refresh)
    }
    if (update.ready && !update.publicCopy) {
        TextButton(onClick = {
            if (Build.VERSION.SDK_INT <= 28 && activity.checkSelfPermission(android.Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
                storagePermission.launch(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
            } else scope.launch { updates.saveToDownloads() }
        }, enabled = !update.busy) { Text(stringResource(R.string.save_apk)) }
    }
    OutlinedButton(onClick = {
        runCatching { activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(LATEST_RELEASE_PAGE))) }
            .onFailure { model.fail(activity.getString(R.string.could_not_open_github, it.message.orEmpty())) }
    }, shapes = ButtonDefaults.shapes(), modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        ButtonContent(R.string.open_github_release, Icons.AutoMirrored.Rounded.OpenInNew)
    }
    TextButton(onClick = {
        activity.startActivity(Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, activity.packageName))
    }) { Text(stringResource(R.string.update_notification_permissions)) }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable private fun UpdateAction(label: Int, icon: ImageVector, enabled: Boolean = true, action: () -> Unit) {
    Button(onClick = action, enabled = enabled, shapes = ButtonDefaults.shapes(), modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
        ButtonContent(label, icon)
    }
}

@Composable private fun RowScope.ButtonContent(label: Int, icon: ImageVector) {
    Icon(icon, null, Modifier.size(ButtonDefaults.IconSize).align(Alignment.CenterVertically))
    Spacer(Modifier.width(ButtonDefaults.IconSpacing))
    Text(stringResource(label))
}
