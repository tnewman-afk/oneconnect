package app.oneconnect.android

import android.content.res.Resources
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource

/**
 * Text chosen outside composition: a shared string resolved where it is shown, or the engine's own words.
 * Arguments may themselves be [UiText].
 */
sealed interface UiText {
    data class Raw(val text: String) : UiText
    data class Res(@StringRes val id: Int, val args: List<Any> = emptyList()) : UiText
    data class Plural(@PluralsRes val id: Int, val count: Int) : UiText
    /** "2 delivered · 1 failed" */
    data class Joined(val parts: List<UiText>) : UiText
}

fun uiText(@StringRes id: Int, vararg args: Any): UiText = UiText.Res(id, args.toList())

/** A failure whose message is shared interface text. */
open class UiTextException(val text: UiText) : Exception(text.toString())

/** Like [require], with a shared string as the message. */
fun ensure(value: Boolean, @StringRes id: Int, vararg args: Any) {
    if (!value) throw UiTextException(UiText.Res(id, args.toList()))
}

/** Our own words when we have them, then the engine's, then [fallback]. */
fun Throwable.toUiText(@StringRes fallback: Int): UiText =
    (this as? UiTextException)?.text ?: message?.let(UiText::Raw) ?: UiText.Res(fallback)

private const val JOINER = " · "

fun UiText.resolve(resources: Resources): String = when (this) {
    is UiText.Raw -> text
    is UiText.Res -> resources.getString(id, *args.map { (it as? UiText)?.resolve(resources) ?: it }.toTypedArray())
    is UiText.Plural -> resources.getQuantityString(id, count, count)
    is UiText.Joined -> parts.joinToString(JOINER) { it.resolve(resources) }
}

@Composable @ReadOnlyComposable
fun UiText.text(): String = when (this) {
    is UiText.Raw -> text
    is UiText.Res -> stringResource(id, *args.map { (it as? UiText)?.text() ?: it }.toTypedArray())
    is UiText.Plural -> pluralStringResource(id, count, count)
    is UiText.Joined -> parts.map { it.text() }.joinToString(JOINER)
}
