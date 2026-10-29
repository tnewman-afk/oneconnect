package app.oneconnect.android

import android.annotation.SuppressLint
import android.content.Context
import android.view.MotionEvent
import android.view.View
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filter
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put
import kotlin.math.atan
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.tan

/** One pen sample as the PC reads it (crates/daemon/src/pen.rs). */
internal data class PenSample(val phase: String, val x: Float, val y: Float, val pressure: Float, val tiltX: Int, val tiltY: Int, val barrel: Boolean, val eraser: Boolean) {
    fun json() = buildJsonObject {
        put("t", phase); put("x", x); put("y", y); put("p", pressure); put("tx", tiltX); put("ty", tiltY)
        if (barrel) put("b", true)
        if (eraser) put("e", true)
    }
    companion object {
        /** Android gives tilt from upright plus a direction; PCs want tilt along each axis, in degrees. */
        fun tilt(tilt: Float, orientation: Float): Pair<Int, Int> {
            val lean = tan(tilt.coerceIn(0f, 1.5f).toDouble())
            val x = Math.toDegrees(atan(sin(orientation.toDouble()) * lean)).toInt().coerceIn(-90, 90)
            val y = Math.toDegrees(atan(-cos(orientation.toDouble()) * lean)).toInt().coerceIn(-90, 90)
            return x to y
        }
        fun phase(action: Int): String? = when (action) {
            MotionEvent.ACTION_DOWN -> "down"
            MotionEvent.ACTION_MOVE -> "move"
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> "up"
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> "hover"
            MotionEvent.ACTION_HOVER_EXIT -> "leave"
            else -> null
        } // not interface text: wire names
    }
}

/** Reads the pen: stylus and eraser always, a finger only until a stylus has been seen (so a resting palm doesn't draw). */
@SuppressLint("ViewConstructor")
private class PenSurface(context: Context, private val out: (PenSample) -> Unit) : View(context) {
    private var stylusSeen = false

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean { read(event); return true }
    override fun onHoverEvent(event: MotionEvent): Boolean { read(event); return true }

    private fun read(event: MotionEvent) {
        val tool = event.getToolType(0)
        val pen = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER
        if (pen) stylusSeen = true else if (stylusSeen || tool != MotionEvent.TOOL_TYPE_FINGER) return
        val phase = PenSample.phase(event.actionMasked) ?: return
        val eraser = tool == MotionEvent.TOOL_TYPE_ERASER
        val barrel = event.buttonState and (MotionEvent.BUTTON_STYLUS_PRIMARY or MotionEvent.BUTTON_SECONDARY) != 0
        fun sample(phase: String, x: Float, y: Float, pressure: Float, tilt: Float, orientation: Float) {
            val (tx, ty) = PenSample.tilt(tilt, orientation)
            out(PenSample(phase, (x / width.coerceAtLeast(1)).coerceIn(0f, 1f), (y / height.coerceAtLeast(1)).coerceIn(0f, 1f),
                if (pen) pressure.coerceIn(0f, 1f) else 0.5f, tx, ty, barrel, eraser))
        }
        // Samples batched between frames keep fast strokes smooth.
        if (phase == "move" || phase == "hover") for (h in 0 until event.historySize)
            sample(phase, event.getHistoricalX(h), event.getHistoricalY(h), event.getHistoricalPressure(h), event.getHistoricalAxisValue(MotionEvent.AXIS_TILT, h), event.getHistoricalAxisValue(MotionEvent.AXIS_ORIENTATION, h))
        sample(phase, event.x, event.y, event.pressure, event.getAxisValue(MotionEvent.AXIS_TILT), event.getAxisValue(MotionEvent.AXIS_ORIENTATION))
    }
}

/** Use this tablet as a PC's drawing tablet (4.6): the area matches the PC's screen shape. */
@Composable internal fun PenPage(peer: Peer, state: AppState) {
    val samples = remember(peer.id) { Channel<PenSample>(Channel.UNLIMITED) }
    var error by remember(peer.id) { mutableStateOf<String?>(null) }
    val enabled = state.running && peer.online
    val screen = state.snapshot.channel(peer.id, "pen", "screen") as? JsonObject
    val ratio = ((screen?.get("w") as? JsonPrimitive)?.doubleOrNull ?: 16.0) / ((screen?.get("h") as? JsonPrimitive)?.doubleOrNull ?: 9.0)
    LaunchedEffect(samples, enabled) {
        if (!enabled) return@LaunchedEffect
        while (true) {
            val batch = mutableListOf(samples.receive())
            while (batch.size < 64) batch += samples.tryReceive().getOrNull() ?: break
            ConnectionRepository.channelSend(peer.id, "pen", "events", buildJsonObject { put("events", JsonArray(batch.map { it.json() })) })
            delay(8)
        }
    }
    LaunchedEffect(peer.id) {
        ConnectionRepository.channelMessages.filter { it.peerId == peer.id && it.channel == "pen" && it.key == "error" }.collect { message ->
            error = ((message.body as? JsonObject)?.get("error") as? JsonPrimitive)?.contentOrNull
        }
    }
    val label = stringResource(R.string.pen_area, peer.name)
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        PageHeading(stringResource(R.string.pen_title), stringResource(R.string.pen_help, peer.name))
        error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            AndroidView(
                factory = { context -> PenSurface(context) { if (enabled) samples.trySend(it) } },
                modifier = Modifier.aspectRatio(ratio.toFloat().coerceIn(0.3f, 4f)).fillMaxSize()
                    .border(1.dp, MaterialTheme.colorScheme.outline, MaterialTheme.shapes.medium).semantics { contentDescription = label },
            )
        }
    }
}
