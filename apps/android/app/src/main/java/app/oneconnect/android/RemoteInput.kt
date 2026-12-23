package app.oneconnect.android

import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.channels.Channel
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Pointer movement is gathered and sent at most once a frame, so a fast drag doesn't queue up. */
private class Mover(private val peer: Peer) {
    val moves = Channel<Pair<String, Offset>>(Channel.UNLIMITED)
    suspend fun run() {
        while (true) {
            var (kind, total) = moves.receive()
            while (true) {
                val next = moves.tryReceive().getOrNull() ?: break
                if (next.first != kind) { send(kind, total); kind = next.first; total = next.second } else total += next.second
            }
            send(kind, total)
            kotlinx.coroutines.delay(16)
        }
    }
    private suspend fun send(kind: String, delta: Offset) {
        if (delta == Offset.Zero) return
        ConnectionRepository.channelSend(peer.id, "input", kind, buildJsonObject { put("dx", delta.x); put("dy", delta.y) })
    }
}

private fun click(peer: Peer, button: String, double: Boolean = false) =
    channelSend(peer, "input", "click", buildJsonObject { put("button", button); put("double", double) })
private fun key(peer: Peer, name: String) = channelSend(peer, "input", "key", buildJsonObject { put("key", name) })

/** Touchpad and keyboard for a PC that allows them. */
@Composable internal fun TouchpadPage(peer: Peer, state: AppState) {
    val mover = remember(peer.id) { Mover(peer) }
    LaunchedEffect(mover) { mover.run() }
    val enabled = state.running && peer.online
    var text by remember { mutableStateOf("") }
    val padLabel = stringResource(R.string.input_pad, peer.name)
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        val dot = MaterialTheme.colorScheme.outline
        Box(Modifier.fillMaxWidth().weight(1f).background(MaterialTheme.colorScheme.surface, RoundedCornerShape(Tokens.Radius.card))
            .drawWithCache {
                // A quiet grid, so it reads as a surface to move on.
                val step = 26.dp.toPx()
                val area = size
                val points = buildList { var y = step; while (y < area.height - step / 2) { var x = step; while (x < area.width - step / 2) { add(Offset(x, y)); x += step }; y += step } }
                onDrawBehind { drawPoints(points, androidx.compose.ui.graphics.PointMode.Points, dot, 2.dp.toPx(), androidx.compose.ui.graphics.StrokeCap.Round, alpha = .38f) }
            }
            .semantics { contentDescription = padLabel }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val started = down.uptimeMillis
                    var moved = false
                    var fingers = 1
                    var ended = started
                    do {
                        val event = awaitPointerEvent()
                        ended = event.changes.first().uptimeMillis
                        val pressed = event.changes.filter { it.pressed }
                        fingers = maxOf(fingers, pressed.size)
                        if (pressed.isNotEmpty()) {
                            val delta = pressed.map { it.positionChange() }.reduce { a, b -> a + b } / pressed.size.toFloat()
                            if (delta.getDistance() > 0.5f) moved = true
                            // Two fingers scroll; one moves the pointer, a little faster than the finger.
                            if (pressed.size >= 2) mover.moves.trySend("scroll" to delta * 2f) else mover.moves.trySend("move" to delta * 1.6f)
                        }
                        event.changes.forEach { it.consume() }
                    } while (event.changes.any { it.pressed })
                    if (!moved) {
                        val held = ended - started
                        click(peer, if (fingers >= 2 || held > 500) "right" else "left")
                    }
                }
            }) {
            Text(stringResource(R.string.input_pad_help), Modifier.align(Alignment.Center).padding(24.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Wide and low, like the buttons under a laptop's touchpad.
            FilledTonalButton(onClick = { click(peer, "left") }, enabled = enabled, modifier = Modifier.weight(1f).heightIn(min = 56.dp), shape = RoundedCornerShape(16.dp, 4.dp, 4.dp, 16.dp)) { Text(stringResource(R.string.input_left_click)) }
            FilledTonalButton(onClick = { click(peer, "right") }, enabled = enabled, modifier = Modifier.weight(1f).heightIn(min = 56.dp), shape = RoundedCornerShape(4.dp, 16.dp, 16.dp, 4.dp)) { Text(stringResource(R.string.input_right_click)) }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(text, { text = it.take(500) }, Modifier.weight(1f), enabled = enabled, singleLine = true, label = { Text(stringResource(R.string.input_type, peer.name)) })
            Button(shape = ControlShape, onClick = { channelSend(peer, "input", "text", buildJsonObject { put("text", text) }); text = "" }, enabled = enabled && text.isNotEmpty()) { Text(stringResource(R.string.input_send_text)) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
            listOf("escape" to R.string.key_escape, "tab" to R.string.key_tab, "backspace" to R.string.key_backspace, "enter" to R.string.key_enter).forEach { (name, label) ->
                Button(onClick = { key(peer, name) }, enabled = enabled, contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).heightIn(min = 48.dp), shape = ControlShape,
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.surface, contentColor = MaterialTheme.colorScheme.onSurface)) { Text(stringResource(label), maxLines = 1) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
            listOf("left" to R.string.key_left, "up" to R.string.key_up, "down" to R.string.key_down, "right" to R.string.key_right).forEach { (name, label) ->
                Button(onClick = { key(peer, name) }, enabled = enabled, contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).heightIn(min = 48.dp), shape = ControlShape,
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.surface, contentColor = MaterialTheme.colorScheme.onSurface)) { Text(stringResource(label), maxLines = 1) }
            }
        }
    }
}

/** Slides: big Next and Back, volume keys too, start, end and black screen. */
@Composable internal fun PresenterPage(peer: Peer, state: AppState) {
    val enabled = state.running && peer.online
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Column(Modifier.fillMaxSize().padding(16.dp).focusRequester(focus).focusable()
        .onPreviewKeyEvent { event ->
            if (!enabled || event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
            when (event.key) {
                Key.VolumeUp -> { key(peer, "right"); true }
                Key.VolumeDown -> { key(peer, "left"); true }
                else -> false
            }
        }, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Button(onClick = { key(peer, "right") }, enabled = enabled, modifier = Modifier.fillMaxWidth().weight(2f), shape = RoundedCornerShape(Tokens.Radius.card)) {
            Icon(Icons.AutoMirrored.Outlined.ArrowForward, null); Spacer(Modifier.width(12.dp)); Text(stringResource(R.string.presenter_next), style = MaterialTheme.typography.headlineSmall)
        }
        FilledTonalButton(onClick = { key(peer, "left") }, enabled = enabled, modifier = Modifier.fillMaxWidth().weight(1f), shape = RoundedCornerShape(Tokens.Radius.card)) {
            Icon(Icons.AutoMirrored.Outlined.ArrowBack, null); Spacer(Modifier.width(12.dp)); Text(stringResource(R.string.presenter_previous), style = MaterialTheme.typography.titleLarge)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(shape = ControlShape, onClick = { key(peer, "f5") }, enabled = enabled, modifier = Modifier.weight(1f)) { Text(stringResource(R.string.presenter_start)) }
            OutlinedButton(shape = ControlShape, onClick = { key(peer, "b") }, enabled = enabled, modifier = Modifier.weight(1f)) { Text(stringResource(R.string.presenter_black)) }
            OutlinedButton(shape = ControlShape, onClick = { key(peer, "escape") }, enabled = enabled, modifier = Modifier.weight(1f)) { Text(stringResource(R.string.presenter_end)) }
        }
        Text(stringResource(R.string.presenter_help), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    }
}
