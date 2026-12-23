param(
    [ValidateSet('arm64-v8a', 'x86_64')]
    [string[]]$Architectures = @('arm64-v8a', 'x86_64'),
    [string]$NdkVersion = '28.2.13676358'
)

$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
$taskSdkRoot = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
$taskNdkRoot = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $taskSdkRoot ('ndk\' + $NdkVersion) }
$taskCompilerRoot = Join-Path $taskNdkRoot 'toolchains\llvm\prebuilt\windows-x86_64\bin'

if (-not (Test-Path -LiteralPath (Join-Path $taskCompilerRoot 'clang.exe'))) {
    throw "Android NDK $NdkVersion was not found. Set ANDROID_HOME or ANDROID_NDK_HOME."
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $taskCargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path -LiteralPath (Join-Path $taskCargoBin 'cargo.exe')) { $env:PATH = $taskCargoBin + ';' + $env:PATH }
}

$taskTargets = @{
    'arm64-v8a' = @{ Target = 'aarch64-linux-android'; Compiler = 'aarch64-linux-android29-clang.cmd' }
    'x86_64' = @{ Target = 'x86_64-linux-android'; Compiler = 'x86_64-linux-android29-clang.cmd' }
}

Push-Location $taskRoot
# Cargo builds here when set. Copying from 'target' regardless would ship an older engine.
$taskBuildRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
try {
    foreach ($taskArchitecture in $Architectures) {
        $taskTarget = $taskTargets[$taskArchitecture].Target
        $taskTargetKey = $taskTarget.Replace('-', '_')
        $taskLinker = Join-Path $taskCompilerRoot $taskTargets[$taskArchitecture].Compiler
        [Environment]::SetEnvironmentVariable('CARGO_TARGET_' + $taskTargetKey.ToUpperInvariant() + '_LINKER', $taskLinker, 'Process')
        [Environment]::SetEnvironmentVariable('CC_' + $taskTargetKey, $taskLinker, 'Process')
        [Environment]::SetEnvironmentVariable('AR_' + $taskTargetKey, (Join-Path $taskCompilerRoot 'llvm-ar.exe'), 'Process')
        $env:RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384'
        & rustup target add $taskTarget
        if ($LASTEXITCODE -ne 0) { throw "Could not prepare Rust target $taskTarget" }
        & cargo build --locked --release -p oneconnect-android-ffi --target $taskTarget
        if ($LASTEXITCODE -ne 0) { throw "Android native build failed for $taskArchitecture" }
        $taskDestination = Join-Path $taskRoot ('apps\android\app\src\main\jniLibs\' + $taskArchitecture)
        New-Item -ItemType Directory -Path $taskDestination -Force | Out-Null
        Copy-Item -LiteralPath (Join-Path $taskBuildRoot ($taskTarget + '\release\liboneconnect_android.so')) -Destination (Join-Path $taskDestination 'liboneconnect_android.so') -Force
    }
} finally {
    Pop-Location
}
