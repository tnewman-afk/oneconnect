package app.oneconnect.android

import androidx.compose.animation.core.*
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.cos
import kotlin.math.sin

/** The shared pieces every screen is built from. */

/** Gives a little under the finger. */
internal fun Modifier.pressable(enabled: Boolean = true): Modifier = composed {
    if (!enabled || !LocalMotion.current) return@composed this
    var pressed by remember { mutableStateOf(false) }
    val scale by animateFloatAsState(if (pressed) .985f else 1f, spring(stiffness = Spring.StiffnessMedium), label = "press")
    scale(scale).pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            pressed = true
            waitForUpOrCancellation(PointerEventPass.Initial)
            pressed = false
        }
    }
}

/** What a device looks like, by the type it reports. */
internal fun deviceKind(peer: Peer): String = peer.deviceType.takeIf { it.isNotBlank() && it != "unknown" } ?: if (peer.platform.lowercase() == "android") "phone" else "desktop"

/**
 * A line drawing of the device: its screen is lit while it is connected and
 * dark when it isn't. Decorative; the name and status say the same in words.
 */
@Composable internal fun DeviceArt(kind: String, online: Boolean, modifier: Modifier = Modifier, size: Dp = 72.dp) {
    val colors = MaterialTheme.colorScheme
    val line = if (online) colors.onSurface else colors.outline
    val lit by animateFloatAsState(if (online) 1f else 0f, if (LocalMotion.current) tween(300) else snap(), label = "screen")
    val glass = colors.onSurface
    Canvas(modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = (w * .03f).coerceAtLeast(1.4.dp.toPx())
        fun screen(x: Float, y: Float, width: Float, height: Float, radius: Float) {
            val at = Offset(x, y)
            val area = Size(width, height)
            drawRoundRect(glass, at, area, CornerRadius(radius), alpha = .05f + .13f * lit)
            drawRoundRect(line, at, area, CornerRadius(radius), style = Stroke(stroke))
        }
        when (kind) {
            "phone" -> {
                screen(w * .30f, h * .10f, w * .40f, h * .80f, w * .08f)
                drawLine(line, Offset(w * .45f, h * .82f), Offset(w * .55f, h * .82f), stroke, StrokeCap.Round)
            }
            "tablet" -> screen(w * .12f, h * .22f, w * .76f, h * .56f, w * .06f)
            "laptop" -> {
                screen(w * .20f, h * .22f, w * .60f, h * .42f, w * .045f)
                drawLine(line, Offset(w * .10f, h * .75f), Offset(w * .90f, h * .75f), stroke * 1.3f, StrokeCap.Round)
            }
            "tv" -> {
                screen(w * .08f, h * .20f, w * .84f, h * .50f, w * .04f)
                listOf(.30f, .70f).forEach { x -> drawLine(line, Offset(w * x - w * .05f, h * .82f), Offset(w * x + w * .05f, h * .82f), stroke, StrokeCap.Round) }
            }
            else -> {
                screen(w * .12f, h * .16f, w * .76f, h * .49f, w * .05f)
                drawLine(line, Offset(w * .5f, h * .66f), Offset(w * .5f, h * .80f), stroke, StrokeCap.Butt)
                drawLine(line, Offset(w * .34f, h * .81f), Offset(w * .66f, h * .81f), stroke, StrokeCap.Round)
            }
        }
    }
}

// The linked loop, as in apps/desktop/public/icon.svg: two halves and the line that joins them.
private const val MARK_LEFT = "M18 37c-8-8 4-24 13-17l8 8" // not interface text
private const val MARK_RIGHT = "M46 27c8 8-4 24-13 17l-8-8" // not interface text

@Composable internal fun BrandMark(modifier: Modifier = Modifier, size: Dp = 32.dp) {
    val ink = MaterialTheme.colorScheme.onSurface
    val link = MaterialTheme.colorScheme.outline
    val halves = remember { listOf(MARK_LEFT, MARK_RIGHT).map { androidx.compose.ui.graphics.vector.PathParser().parsePathString(it).toPath() } }
    Canvas(modifier.size(size)) {
        scale(this.size.minDimension / 64f, Offset.Zero) {
            val stroke = Stroke(6.4f, cap = StrokeCap.Round, join = StrokeJoin.Round)
            halves.forEach { drawPath(it, ink, style = stroke) }
            drawLine(link, Offset(24f, 39f), Offset(40f, 23f), 6.4f, StrokeCap.Round)
        }
    }
}

/** The welcome picture: a PC and a phone, joined. */
@Composable internal fun WelcomeArt(modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
        DeviceArt("desktop", true, size = 148.dp)
        val line = MaterialTheme.colorScheme.outline
        Canvas(Modifier.width(36.dp).height(2.dp)) { drawLine(line, Offset(0f, size.height / 2), Offset(size.width, size.height / 2), 2.dp.toPx(), StrokeCap.Round, PathEffect.dashPathEffect(floatArrayOf(1f, 7.dp.toPx()))) }
        DeviceArt("phone", true, size = 124.dp)
    }
}

/** Rings spreading from this phone while it looks for others; each device found sits on a ring. */
@Composable internal fun Radar(found: List<Peer>, searching: Boolean, modifier: Modifier = Modifier, size: Dp = 220.dp) {
    val motion = LocalMotion.current && searching
    val accent = MaterialTheme.colorScheme.onSurface
    val quiet = MaterialTheme.colorScheme.outlineVariant
    val sweep = if (motion) rememberInfiniteTransition(label = "radar").animateFloat(0f, 1f, infiniteRepeatable(tween(3200, easing = LinearEasing)), label = "radar").value else 0f
    Box(modifier.size(size), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val reach = this.size.minDimension / 2
            listOf(.42f, .7f, .98f).forEach { drawCircle(quiet, reach * it, style = Stroke(1.dp.toPx())) }
            if (motion) {
                drawCircle(accent, reach * (.3f + .68f * sweep), alpha = (1f - sweep) * .35f, style = Stroke(1.dp.toPx()))
            }
        }
        Surface(shape = CircleShape, color = MaterialTheme.colorScheme.surface, modifier = Modifier.size(size * .3f)) { DeviceArt("phone", true, Modifier.padding(8.dp), size * .24f) }
        found.take(5).forEachIndexed { index, peer ->
            // Spread around the outer rings, starting at the top right.
            val angle = Math.toRadians(-52.0 + index * 74.0)
            val distance = size / 2 * (if (index % 2 == 0) .82f else .64f)
            Surface(shape = CircleShape, color = MaterialTheme.colorScheme.surfaceVariant, modifier = Modifier.offset(distance * cos(angle).toFloat(), distance * sin(angle).toFloat()).size(size * .19f)) {
                DeviceArt(deviceKind(peer), true, Modifier.padding(6.dp), size * .16f)
            }
        }
    }
}

/** A dot and a few words: "Connected · Wi‑Fi · 12 ms". */
@Composable internal fun StatusLine(text: String, online: Boolean, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        StatusDot(online)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
@Composable internal fun StatusDot(on: Boolean, modifier: Modifier = Modifier) {
    Box(modifier.size(7.dp).background(if (on) LocalOnline.current else MaterialTheme.colorScheme.outline, CircleShape))
}

/** Every button is this shape. */
internal val ControlShape = RoundedCornerShape(Tokens.Radius.control)

/** A thin line around a card, as everywhere in the app. */
@Composable internal fun hairline(selected: Boolean = false) = BorderStroke(1.dp, if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant)

/** Rows that belong together: one bordered card, a line between rows, under one heading. */
@Composable internal fun Group(title: String?, modifier: Modifier = Modifier, rows: List<@Composable (Shape) -> Unit>) {
    Column(modifier.fillMaxWidth()) {
        if (title != null) GroupTitle(title)
        if (rows.isNotEmpty()) Surface(shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface, border = hairline()) {
            Column { rows.forEachIndexed { index, row -> if (index > 0) HorizontalDivider(); row(RectangleShape) } }
        }
    }
}
@Composable internal fun GroupTitle(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier.padding(start = 4.dp, top = 6.dp, bottom = 8.dp).semantics { heading() })
}

/** One row of a [Group]. */
@Composable internal fun GroupRow(
    shape: Shape, title: String, modifier: Modifier = Modifier, help: String? = null, icon: ImageVector? = null, enabled: Boolean = true,
    onClick: (() -> Unit)? = null, chevron: Boolean = onClick != null, below: (@Composable () -> Unit)? = null, trailing: (@Composable () -> Unit)? = null,
) {
    val content: @Composable () -> Unit = {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 13.dp)) {
            Row(Modifier.fillMaxWidth().heightIn(min = 42.dp), verticalAlignment = Alignment.CenterVertically) {
                if (icon != null) { Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant); Spacer(Modifier.width(16.dp)) }
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.titleMedium)
                    if (!help.isNullOrBlank()) Text(help, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 2.dp))
                }
                if (trailing != null) { Spacer(Modifier.width(12.dp)); trailing() }
                if (chevron) { Spacer(Modifier.width(8.dp)); Icon(Icons.Outlined.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            below?.invoke()
        }
    }
    if (onClick != null) Surface(onClick = { Haptics.play(Haptics.Kind.TAP); onClick() }, enabled = enabled, shape = shape, color = MaterialTheme.colorScheme.surface, modifier = modifier.fillMaxWidth()) { content() }
    else Surface(shape = shape, color = MaterialTheme.colorScheme.surface, modifier = modifier.fillMaxWidth()) { content() }
}

/** A row that is a switch: the whole row toggles, and is read as one thing. */
@Composable internal fun SwitchRow(shape: Shape, title: String, help: String?, checked: Boolean, icon: ImageVector? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Surface(checked = checked, onCheckedChange = { Haptics.toggle(it); onChange(it) }, enabled = enabled, shape = shape, color = MaterialTheme.colorScheme.surface,
        modifier = Modifier.fillMaxWidth().semantics { role = Role.Switch }) {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 13.dp).heightIn(min = 42.dp), verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) { Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant); Spacer(Modifier.width(16.dp)) }
            Column(Modifier.weight(1f).padding(end = 14.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                if (!help.isNullOrBlank()) Text(help, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 2.dp))
            }
            Switch(checked, onCheckedChange = null, enabled = enabled)
        }
    }
}

/** One of a few options in a segmented control; more than fit side by side wrap onto new lines. */
@Composable internal fun <T> Choices(options: List<Pair<T, String>>, selected: T?, enabled: Boolean = true, modifier: Modifier = Modifier, onSelect: (T) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val inner = RoundedCornerShape(8.dp)
    @Composable fun Segment(value: T, label: String, segment: Modifier) {
        val chosen = value == selected
        Box(segment.clip(inner).background(if (chosen) LocalSelected.current else Color.Transparent)
            .selectable(chosen, enabled = enabled, role = Role.RadioButton) { Haptics.play(Haptics.Kind.TAP); onSelect(value) }
            .heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
            Text(label, style = MaterialTheme.typography.titleSmall, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                color = (if (chosen) colors.onSurface else colors.onSurfaceVariant).copy(alpha = if (enabled) 1f else .5f))
        }
    }
    Box(modifier.fillMaxWidth().clip(RoundedCornerShape(11.dp)).background(colors.surfaceVariant).selectableGroup().padding(3.dp)) {
        if (options.size <= 3) Row(Modifier.height(IntrinsicSize.Min)) { options.forEach { (value, label) -> Segment(value, label, Modifier.weight(1f).fillMaxHeight()) } }
        else FlowRow { options.forEach { (value, label) -> Segment(value, label, Modifier) } }
    }
}

/** The app's own bar of destinations: a line above it, and the current one simply brighter. */
@Composable internal fun TabBar(items: List<Destination>, current: Destination, onSelect: (Destination) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.background(colors.background)) {
        HorizontalDivider()
        Row(Modifier.fillMaxWidth().navigationBarsPadding().selectableGroup()) {
            items.forEach { item ->
                val chosen = item == current
                Column(Modifier.weight(1f).selectable(chosen, role = Role.Tab) { Haptics.play(Haptics.Kind.TICK); onSelect(item) }.heightIn(min = 64.dp).padding(vertical = 9.dp),
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterVertically)) {
                    Icon(item.icon, null, Modifier.size(24.dp), tint = if (chosen) colors.onSurface else colors.onSurfaceVariant)
                    Text(stringResource(item.label), style = MaterialTheme.typography.labelMedium, color = if (chosen) colors.onSurface else colors.onSurfaceVariant)
                }
            }
        }
    }
}

/** A few numbers worth seeing first, in one card: label, value, detail. */
internal data class Stat(val label: String, val value: String, val detail: String?)
@Composable internal fun StatGrid(stats: List<Stat>, modifier: Modifier = Modifier) {
    Surface(modifier.fillMaxWidth(), shape = RoundedCornerShape(Tokens.Radius.card), color = MaterialTheme.colorScheme.surface, border = hairline()) {
        Column {
            stats.chunked(2).forEachIndexed { index, pair ->
                if (index > 0) HorizontalDivider()
                Row(Modifier.height(IntrinsicSize.Min)) {
                    pair.forEachIndexed { i, stat ->
                        if (i > 0) VerticalDivider()
                        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}.padding(horizontal = 16.dp, vertical = 14.dp)) {
                            Text(stat.label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(stat.value, style = MaterialTheme.typography.headlineMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(vertical = 2.dp))
                            stat.detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = .8f)) }
                        }
                    }
                }
            }
        }
    }
}
