package app.oneconnect.android

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

/** Drawing modules and an opaque ID; the secret token stays in the engine. */
@Serializable data class PairingCode(val id: String, val modules: List<String>, val expiresInSeconds: Long)

/** This phone's numeric addresses with the listening port, for the code. */
internal fun localEndpoints(port: Int): List<String> = runCatching {
    java.net.NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback }
        .flatMap { it.inetAddresses.toList() }.filterIsInstance<java.net.Inet4Address>()
        .filterNot { it.isLoopbackAddress || it.isLinkLocalAddress }
        .mapNotNull { it.hostAddress?.let { host -> "$host:$port" } }.distinct().take(4)
}.getOrDefault(emptyList())

/**
 * "Show my code": another phone or a PC with a camera scans this one. The
 * code renews quietly before it expires and is revoked when closed; when the
 * scanning device's request arrives the dialog hands over to it.
 */
@Composable internal fun ShowCodeDialog(state: AppState, onDismiss: () -> Unit, onRequest: (String) -> Unit) {
    var code by remember { mutableStateOf<PairingCode?>(null) }
    var error by remember { mutableStateOf<UiText?>(null) }
    val port = state.snapshot.localDevice.port
    val requests = remember { state.snapshot.pairingRequests.map { it.id }.toSet() }
    LaunchedEffect(state.snapshot.pairingRequests) {
        state.snapshot.pairingRequests.firstOrNull { it.id !in requests }?.let { onRequest(it.id) }
    }
    LaunchedEffect(port) {
        while (true) {
            val endpoints = withContext(Dispatchers.IO) { localEndpoints(port) }
            val next = runCatching { ConnectionRepository.createInvitation(endpoints) }
            next.onSuccess { code = it; error = null }.onFailure { error = it.toUiText(R.string.pairing_code_failed) }
            delay(((next.getOrNull()?.expiresInSeconds ?: 15) - 10).coerceAtLeast(5) * 1000)
            next.getOrNull()?.let { ConnectionRepository.revokeInvitation(it.id) }
        }
    }
    DisposableEffect(Unit) { onDispose { code?.let { ConnectionRepository.revokeInvitationLater(it.id) } } }
    val label = stringResource(R.string.pairing_qr_label)
    AlertDialog(onDismissRequest = onDismiss, title = { Text(stringResource(R.string.action_show_my_code)) },
        text = {
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(stringResource(R.string.phone_show_code_help), style = MaterialTheme.typography.bodyMedium)
                val current = code
                if (current == null) {
                    if (error != null) Text(error!!.text(), color = MaterialTheme.colorScheme.error) else CircularProgressIndicator()
                } else {
                    val dark = Tokens.Light.qrDark
                    Canvas(Modifier.size(240.dp).background(Tokens.Light.qrLight).padding(12.dp).semantics { contentDescription = label }) {
                        val cells = current.modules.size.coerceAtLeast(1)
                        val cell = size.minDimension / cells
                        current.modules.forEachIndexed { y, row ->
                            row.forEachIndexed { x, bit -> if (bit == '1') drawRect(dark, Offset(x * cell, y * cell), Size(cell, cell)) }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.phone_close)) } })
}
