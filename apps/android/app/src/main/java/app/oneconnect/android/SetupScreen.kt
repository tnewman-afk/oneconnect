package app.oneconnect.android

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** What the setup screens show and do. Made by the activity; screens drawn without one have no setup. */
@Stable internal class SetupController(private val context: Context, private val scope: CoroutineScope, private val request: (List<String>) -> Unit) {
    var states by mutableStateOf(PhoneSetup.states(context)); private set
    /** The item being set up now, while the helper works through them. */
    var working by mutableStateOf<SetupItem?>(null); private set
    var running by mutableStateOf(false); private set
    var wanted by mutableStateOf(PhoneSetup.recommended); private set
    /** Allowing Shizuku from here carries straight on into the setup. */
    private var runWhenReady = false

    val missing: List<SetupItem> get() = states.filterValues { it != SetupState.DONE }.keys.toList()
    val essentialsLeft: Int get() = missing.count { it.essential }

    fun refresh() { states = PhoneSetup.states(context) }
    fun include(item: SetupItem, on: Boolean) { wanted = if (on) wanted + item else wanted - item }

    fun allowAndRun() { runWhenReady = true; ShizukuLink.ask() }
    fun shizukuChanged(state: ShizukuLink.State) {
        if (state == ShizukuLink.State.READY && runWhenReady) { runWhenReady = false; runAll() }
        if (state == ShizukuLink.State.REFUSED) runWhenReady = false
    }
    fun runAll() {
        if (running) return
        running = true
        scope.launch {
            try {
                PhoneSetup.run(context, wanted) { item, state ->
                    working = item
                    if (state != null) states = states + (item to state)
                }
            } finally { working = null; running = false; refresh() }
            Haptics.play(Haptics.Kind.CONFIRM)
        }
    }

    /** By hand: Android's own question where there is one, else the settings screen for it. */
    fun turnOn(item: SetupItem) {
        val permissions = PhoneSetup.permissions(item)
        if (permissions.isNotEmpty()) request(permissions) else PhoneSetup.openSettings(context, item)
    }
    fun answered(granted: Map<String, Boolean>, askAgain: (String) -> Boolean) {
        refresh()
        if (BluetoothLink.allowed(context)) BluetoothLink.permissionGranted()
        // Once Android stops asking, only its settings can change the answer.
        val refused = granted.filterValues { !it }.keys.filterNot(askAgain)
        SetupItem.entries.find { item -> PhoneSetup.permissions(item).any { it in refused } }?.let { PhoneSetup.openSettings(context, it) }
    }
    fun confirmAutostart() { PhoneSetup.confirmAutostart(context); refresh() }
    fun openShizuku() { runCatching { context.startActivity(ShizukuLink.openIntent(context).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) } }
}

/** Kept up to date while the app is shown, so coming back from Android's settings shows the new state. */
@Composable internal fun rememberSetupController(): SetupController {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val holder = remember { arrayOfNulls<SetupController>(1) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        val activity = context as? android.app.Activity
        holder[0]?.answered(granted) { permission -> activity?.shouldShowRequestPermissionRationale(permission) != false }
    }
    val controller = remember { SetupController(context.applicationContext, scope) { launcher.launch(it.toTypedArray()) }.also { holder[0] = it } }
    val shizuku by ShizukuLink.state.collectAsStateWithLifecycle()
    LaunchedEffect(shizuku) { controller.shizukuChanged(shizuku) }
    LifecycleResumeEffect(controller) { ShizukuLink.refresh(); controller.refresh(); onPauseOrDispose {} }
    return controller
}

/** The first start: what OneConnect does, then setup, then the first device. */
@Composable internal fun WelcomeFlow(setup: SetupController, onDone: (addDevice: Boolean) -> Unit) {
    var started by rememberSaveable { mutableStateOf(false) }
    val motion = LocalMotion.current
    BackHandler(enabled = started) { started = false }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        AnimatedContent(started, label = "welcome", transitionSpec = {
            if (!motion) EnterTransition.None togetherWith ExitTransition.None
            else (slideInHorizontally(tween(420)) { if (targetState) it / 3 else -it / 3 } + fadeIn(tween(320))) togetherWith (slideOutHorizontally(tween(420)) { if (targetState) -it / 3 else it / 3 } + fadeOut(tween(200)))
        }) { setUp ->
            // Fills the screen, and scrolls once large text no longer fits it.
            if (!setUp) BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) { Column(Modifier.verticalScroll(rememberScrollState()).heightIn(min = maxHeight).height(IntrinsicSize.Min).padding(horizontal = 28.dp, vertical = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    BrandMark(size = 26.dp); Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleLarge)
                }
                Spacer(Modifier.weight(1f).heightIn(min = 32.dp))
                WelcomeArt()
                Spacer(Modifier.weight(.8f).heightIn(min = 28.dp))
                Text(stringResource(R.string.welcome_title), style = MaterialTheme.typography.displaySmall, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
                Text(stringResource(R.string.welcome_body), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 16.dp).widthIn(max = 460.dp))
                Spacer(Modifier.weight(1f).heightIn(min = 32.dp))
                BigButton(stringResource(R.string.welcome_start), Modifier.widthIn(max = 460.dp)) { started = true }
            } } else Scaffold(containerColor = MaterialTheme.colorScheme.background, bottomBar = {
                Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).navigationBarsPadding().padding(horizontal = 20.dp, vertical = 14.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = { onDone(false) }, modifier = Modifier.heightIn(min = 52.dp)) { Text(stringResource(R.string.phone_setup_later)) }
                    BigButton(stringResource(R.string.phone_setup_add_device), Modifier.weight(1f), enabled = !setup.running, tonal = setup.essentialsLeft > 0) { onDone(true) }
                }
            }) { padding -> SetupList(setup, Modifier.padding(padding)) }
        }
    }
}

/** The same setup, from Settings or the card on the device list. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable internal fun SetupScreen(setup: SetupController, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    Scaffold(containerColor = MaterialTheme.colorScheme.background, topBar = {
        TopAppBar(title = {}, navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.action_back)) } },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background))
    }) { padding -> SetupList(setup, Modifier.padding(padding)) }
}

@Composable private fun SetupList(setup: SetupController, modifier: Modifier) {
    val shizuku by ShizukuLink.state.collectAsStateWithLifecycle()
    val automatic = shizuku == ShizukuLink.State.READY || shizuku == ShizukuLink.State.ASK
    var disclosure by remember { mutableStateOf<(() -> Unit)?>(null) }
    disclosure?.let { agree ->
        AlertDialog(onDismissRequest = { disclosure = null }, icon = { Icon(Icons.Outlined.TouchApp, null) }, title = { Text(stringResource(R.string.remote_disclosure_title)) }, text = { Text(stringResource(R.string.remote_disclosure_body)) },
            confirmButton = { Button(shape = ControlShape, onClick = { disclosure = null; agree() }) { Text(stringResource(if (automatic) R.string.action_allow else R.string.remote_disclosure_agree)) } },
            dismissButton = { TextButton(onClick = { disclosure = null }) { Text(stringResource(R.string.action_not_now)) } })
    }
    val items = setup.states.keys.toList()
    @Composable fun row(item: SetupItem, shape: Shape) = SetupRow(setup, item, shape, selectable = automatic) { act -> if (item == SetupItem.REMOTE) disclosure = act else act() }
    LazyColumn(modifier.fillMaxSize(), contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
        item(key = "progress") { SetupProgress(setup) }
        item(key = "shizuku") { ShizukuCard(setup, shizuku) }
        item(key = "essentials") { Group(stringResource(R.string.phone_setup_essentials), rows = items.filter { it.essential }.map { item -> { shape -> row(item, shape) } }) }
        item(key = "features") { Group(stringResource(R.string.phone_setup_features), rows = items.filterNot { it.essential }.map { item -> { shape -> row(item, shape) } }) }
    }
}

@Composable private fun SetupProgress(setup: SetupController) {
    // The ring counts what keeps the phone connected; features are each their own choice.
    val total = setup.states.keys.count { it.essential }.coerceAtLeast(1)
    val left = setup.essentialsLeft
    val done = total - left
    val share by androidx.compose.animation.core.animateFloatAsState(done / total.toFloat(), if (LocalMotion.current) tween(600) else androidx.compose.animation.core.snap(), label = "setup")
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(20.dp)) {
        Box(Modifier.size(64.dp), contentAlignment = Alignment.Center) {
            CircularProgressIndicator({ 1f }, Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surfaceVariant, strokeWidth = 4.dp)
            CircularProgressIndicator({ share }, Modifier.fillMaxSize(), strokeWidth = 4.dp, trackColor = androidx.compose.ui.graphics.Color.Transparent)
            if (left == 0) Icon(Icons.Outlined.Check, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(26.dp))
            else Text("$done/$total", style = MaterialTheme.typography.titleMedium) // not interface text: a fraction
        }
        Column(Modifier.weight(1f)) {
            Text(if (left == 0) stringResource(R.string.phone_setup_ready) else pluralStringResource(R.plurals.phone_setup_left, left, left), style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
            Text(stringResource(if (left == 0) R.string.phone_setup_ready_help else R.string.phone_setup_left_help), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 4.dp))
        }
    }
}

@Composable private fun ShizukuCard(setup: SetupController, state: ShizukuLink.State) {
    val ready = state == ShizukuLink.State.READY
    val somethingLeft = setup.missing.any { it in setup.wanted && PhoneSetup.jobs(it).isNotEmpty() }
    Surface(shape = RoundedCornerShape(Tokens.Radius.sheet), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().padding(22.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Icon(Icons.Outlined.Bolt, null, Modifier.size(26.dp))
                Column {
                    Text(stringResource(if (ready && !somethingLeft) R.string.shizuku_active else R.string.shizuku_title), style = MaterialTheme.typography.titleLarge)
                    if (!ready || somethingLeft) Text(stringResource(R.string.shizuku_name), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (!ready || somethingLeft) Text(stringResource(when (state) {
                ShizukuLink.State.MISSING -> R.string.shizuku_missing
                ShizukuLink.State.STOPPED -> R.string.shizuku_stopped
                ShizukuLink.State.REFUSED -> R.string.shizuku_refused
                else -> R.string.shizuku_help
            }), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.shizuku_extras), style = MaterialTheme.typography.titleSmall)
                Extra(Icons.Outlined.Autorenew, stringResource(R.string.shizuku_extra_keep))
                Extra(Icons.Outlined.ContentPasteGo, stringResource(R.string.shizuku_extra_clipboard))
                Extra(Icons.Outlined.Lock, stringResource(R.string.shizuku_extra_lock))
                Extra(Icons.Outlined.Keyboard, stringResource(R.string.shizuku_extra_keyboard))
            }
            val working = setup.working
            when {
                setup.running -> Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                    Text(stringResource(R.string.shizuku_working, working?.let { stringResource(it.title) }.orEmpty()), style = MaterialTheme.typography.bodyMedium)
                }
                ready && somethingLeft -> BigButton(stringResource(R.string.shizuku_run)) { setup.runAll() }
                ready -> Unit
                state == ShizukuLink.State.ASK -> BigButton(stringResource(R.string.shizuku_allow)) { setup.allowAndRun() }
                else -> BigButton(stringResource(if (state == ShizukuLink.State.MISSING) R.string.shizuku_get else R.string.shizuku_open), tonal = state == ShizukuLink.State.MISSING) { setup.openShizuku() }
            }
        }
    }
}
@Composable private fun Extra(icon: ImageVector, text: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(20.dp)); Text(text, style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable private fun SetupRow(setup: SetupController, item: SetupItem, shape: Shape, selectable: Boolean, confirmFirst: (() -> Unit) -> Unit) {
    val state = setup.states[item] ?: return
    val name = stringResource(item.title)
    val byHand = state == SetupState.CHECK || PhoneSetup.jobs(item).isEmpty()
    GroupRow(shape, name, help = stringResource(if (state == SetupState.CHECK) R.string.phone_setup_check_help else item.help), icon = item.icon,
        trailing = {
            val include = stringResource(R.string.phone_setup_include, name)
            val turnOn = stringResource(R.string.phone_setup_turn_on_named, name)
            when {
                state == SetupState.DONE -> DoneMark()
                setup.working == item -> CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 3.dp)
                selectable && !byHand -> Checkbox(item in setup.wanted, { on -> Haptics.toggle(on); if (on) confirmFirst { setup.include(item, true) } else setup.include(item, false) },
                    enabled = !setup.running, modifier = Modifier.semantics { contentDescription = include })
                else -> FilledTonalButton(shape = ControlShape, onClick = { confirmFirst { setup.turnOn(item) } }, contentPadding = PaddingValues(horizontal = 16.dp), modifier = Modifier.semantics { contentDescription = turnOn }) { Text(stringResource(R.string.phone_setup_turn_on)) }
            }
        },
        below = if (state != SetupState.CHECK) null else {
            { TextButton(onClick = setup::confirmAutostart, modifier = Modifier.padding(start = 42.dp)) { Text(stringResource(R.string.phone_setup_confirm)) } }
        })
}

@Composable private fun DoneMark() {
    val label = stringResource(R.string.phone_setup_on)
    Icon(Icons.Outlined.CheckCircle, label, Modifier.size(24.dp), tint = LocalOnline.current)
}

/** The one main action of a screen or card. */
@Composable internal fun BigButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, icon: ImageVector? = null, tonal: Boolean = false, onClick: () -> Unit) {
    val content: @Composable RowScope.() -> Unit = {
        if (icon != null) { Icon(icon, null, Modifier.size(20.dp)); Spacer(Modifier.width(10.dp)) }
        Text(text, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
    }
    val size = modifier.fillMaxWidth().heightIn(min = 52.dp)
    val shape = RoundedCornerShape(Tokens.Radius.control)
    if (tonal) FilledTonalButton(onClick, size, enabled, shape, content = content) else Button(onClick, size, enabled, shape, content = content)
}
