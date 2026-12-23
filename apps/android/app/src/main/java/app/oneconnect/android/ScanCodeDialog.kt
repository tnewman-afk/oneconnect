package app.oneconnect.android

import android.Manifest
import android.content.pm.PackageManager
import android.os.SystemClock
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.Executors

@Composable internal fun ScanCodeDialog(onDismiss: () -> Unit, onUseAddress: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var allowed by remember { mutableStateOf(ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    var denied by remember { mutableStateOf(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it; denied = !it }
    val dismiss by rememberUpdatedState(onDismiss)
    DisposableEffect(lifecycle) {
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) dismiss() }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    Dialog(onDismissRequest = onDismiss) {
        Surface(shape = RoundedCornerShape(28.dp), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(22.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Icon(Icons.Outlined.QrCodeScanner, null, tint = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.scan_title), style = MaterialTheme.typography.headlineSmall)
                Text(stringResource(R.string.scan_help), color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (allowed) PairingCameraPreview(onCode)
                else Column(Modifier.fillMaxWidth().padding(vertical = 18.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Icon(Icons.Outlined.CameraAlt, null, Modifier.size(40.dp), tint = MaterialTheme.colorScheme.primary)
                    Text(stringResource(if (denied) R.string.scan_camera_off else R.string.scan_private), style = MaterialTheme.typography.bodyMedium)
                    Button(shape = ControlShape, onClick = { permission.launch(Manifest.permission.CAMERA) }) { Text(stringResource(R.string.scan_allow_camera)) }
                }
                Text(stringResource(R.string.scan_after_scan), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    TextButton(onClick = onUseAddress) { Text(stringResource(R.string.scan_use_address)) }
                    TextButton(onClick = onDismiss) { Text(stringResource(R.string.phone_close)) }
                }
            }
        }
    }
}

@Composable private fun PairingCameraPreview(onCode: (String) -> Unit) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val main = remember(context) { ContextCompat.getMainExecutor(context) }
    val view = remember(context) { PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    val worker = remember { Executors.newSingleThreadExecutor() }
    val gate = remember { CameraScanGate() }
    val decoder = remember { PairingQrDecoder() }
    val preview = remember { Preview.Builder().build() }
    val analysis = remember { ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
        .setResolutionSelector(ResolutionSelector.Builder().setResolutionStrategy(ResolutionStrategy(Size(640, 480), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER)).build()).build() }
    var provider by remember { mutableStateOf<ProcessCameraProvider?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val unavailable = stringResource(R.string.scan_unavailable)
    val notOneConnect = stringResource(R.string.scan_not_one_connect)
    val deliver by rememberUpdatedState(onCode)
    DisposableEffect(context) {
        var disposed = false
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({ if (!disposed) runCatching { provider = future.get() }.onFailure { problem = unavailable } }, main)
        onDispose { disposed = true; gate.close(); analysis.clearAnalyzer(); provider?.unbind(preview, analysis); worker.shutdownNow() }
    }
    LifecycleResumeEffect(provider, lifecycleOwner) {
        gate.resume()
        val camera = provider
        if (camera != null) runCatching {
            val selector = when {
                camera.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) -> CameraSelector.DEFAULT_BACK_CAMERA
                camera.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) -> CameraSelector.DEFAULT_FRONT_CAMERA
                else -> error("no camera")
            }
            var lastFrame = 0L
            analysis.setAnalyzer(worker) { frame ->
                try {
                    val token = gate.frame()
                    val now = SystemClock.elapsedRealtime()
                    if (token != null && now - lastFrame >= 250) {
                        lastFrame = now
                        val plane = frame.planes.firstOrNull()
                        val bytes = plane?.let { copyQrLuminance(it.buffer, frame.width, frame.height, it.rowStride, it.pixelStride) }
                        val result = bytes?.let { decoder.decode(it, frame.width, frame.height) }
                        if (result != null) main.execute {
                            if (gate.isCurrent(token)) {
                                if (runCatching { requirePairingCode(result) }.isSuccess) {
                                    if (gate.accept(token)) { analysis.clearAnalyzer(); camera.unbind(preview, analysis); deliver(result) }
                                } else problem = notOneConnect
                            }
                        }
                    }
                } finally { frame.close() }
            }
            preview.surfaceProvider = view.surfaceProvider
            camera.bindToLifecycle(lifecycleOwner, selector, preview, analysis)
        }.onFailure { problem = unavailable }
        onPauseOrDispose { gate.pause(); analysis.clearAnalyzer(); camera?.unbind(preview, analysis) }
    }
    Box(Modifier.fillMaxWidth().height(280.dp).clip(RoundedCornerShape(20.dp)).background(MaterialTheme.colorScheme.surfaceVariant)) {
        AndroidView(factory = { view }, modifier = Modifier.fillMaxSize())
        Box(Modifier.size(180.dp).align(Alignment.Center).border(2.dp, MaterialTheme.colorScheme.primary, RoundedCornerShape(18.dp)))
        problem?.let { Surface(Modifier.align(Alignment.BottomCenter).padding(10.dp), shape = RoundedCornerShape(12.dp)) { Text(it, Modifier.padding(12.dp), style = MaterialTheme.typography.bodySmall) } }
    }
}
