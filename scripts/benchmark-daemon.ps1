param(
    [ValidateRange(10, 120)] [int]$Seconds = 30,
    [string]$DaemonPath
)

$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
if (-not $DaemonPath) { $DaemonPath = Join-Path $taskRoot 'target\release\oneconnect-daemon.exe' }
$taskExe = (Resolve-Path -LiteralPath $DaemonPath).Path
$taskArtifacts = Join-Path $taskRoot '.artifacts\benchmarks'
New-Item -ItemType Directory -Path $taskArtifacts -Force | Out-Null
$taskFixture = Join-Path $taskArtifacts ('fixture-' + [guid]::NewGuid().ToString())
$taskStorage = Join-Path $taskFixture 'state'
$taskReceive = Join-Path $taskFixture 'received'
New-Item -ItemType Directory -Path $taskStorage -Force | Out-Null
$taskProcess = $null
try {
    $taskProcess = Start-Process -FilePath $taskExe -ArgumentList @('--storage-dir', ('"' + $taskStorage + '"'), '--receive-dir', ('"' + $taskReceive + '"'), '--name', '"Benchmark fixture"') -WindowStyle Hidden -PassThru
    Start-Sleep -Seconds 2
    $taskProcess.Refresh()
    if ($taskProcess.HasExited) { throw 'Benchmark daemon did not start.' }
    $taskInitialCpu = $taskProcess.TotalProcessorTime.TotalSeconds
    $taskTimer = [Diagnostics.Stopwatch]::StartNew()
    $taskSamples = @()
    for ($taskSample = 0; $taskSample -lt $Seconds; $taskSample++) {
        Start-Sleep -Seconds 1
        $taskProcess.Refresh()
        if ($taskProcess.HasExited) { throw 'Benchmark daemon stopped unexpectedly.' }
        $taskSamples += [double]$taskProcess.WorkingSet64 / 1MB
    }
    $taskTimer.Stop()
    $taskCpuSeconds = $taskProcess.TotalProcessorTime.TotalSeconds - $taskInitialCpu
    $taskSummary = [ordered]@{
        scenario = 'Release daemon, UI closed, mDNS enabled, no paired peers, otherwise idle'
        durationSeconds = [math]::Round($taskTimer.Elapsed.TotalSeconds, 3)
        cpuPercentOfOneCore = [math]::Round(100 * $taskCpuSeconds / $taskTimer.Elapsed.TotalSeconds, 4)
        averageWorkingSetMiB = [math]::Round(($taskSamples | Measure-Object -Average).Average, 3)
        peakWorkingSetMiB = [math]::Round(($taskSamples | Measure-Object -Maximum).Maximum, 3)
        samples = $taskSamples.Count
        binarySha256 = (Get-FileHash -LiteralPath $taskExe -Algorithm SHA256).Hash.ToLowerInvariant()
        os = (Get-CimInstance Win32_OperatingSystem).Caption
        cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
        atUtc = [DateTime]::UtcNow.ToString('o')
        limitations = 'Single Windows machine, no paired peers; excludes desktop/WebView, transfer load, LAN throughput and Android battery.'
    }
    $taskReport = Join-Path $taskArtifacts 'windows-idle.json'
    $taskSummary | ConvertTo-Json | Set-Content -LiteralPath $taskReport -Encoding utf8
    $taskSummary | ConvertTo-Json
    Write-Output ('Report: ' + $taskReport)
} finally {
    if ($taskProcess) {
        $taskRunning = Get-CimInstance Win32_Process -Filter ('ProcessId = ' + $taskProcess.Id)
        if ($taskRunning -and $taskRunning.ExecutablePath -eq $taskExe -and $taskRunning.CommandLine.Contains($taskFixture)) {
            Stop-Process -Id $taskProcess.Id -Force
        }
    }
    if (Test-Path -LiteralPath $taskFixture) {
        $taskResolved = (Resolve-Path -LiteralPath $taskFixture).Path
        $taskExpectedParent = (Resolve-Path -LiteralPath $taskArtifacts).Path
        if ((Split-Path -Parent $taskResolved) -ne $taskExpectedParent) { throw 'Refusing to remove benchmark files outside the fixture directory.' }
        Remove-Item -LiteralPath $taskResolved -Recurse -Force
    }
}
