package dev.supermd.studio

import android.app.Application

/** Release builds only ever update from GitHub, signed with Reze's release key. */
@Suppress("UNUSED_PARAMETER")
internal fun updateEndpoints(app:Application):UpdateEndpoints = officialEndpoints
