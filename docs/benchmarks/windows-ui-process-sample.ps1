#Requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, [int]::MaxValue)][int]$DesktopProcessId,
    [Parameter(Mandatory)][ValidateRange(1, [int]::MaxValue)][int]$DaemonProcessId,
    [Parameter(Mandatory)][string]$DesktopPath,
    [Parameter(Mandatory)][string]$DaemonPath,
    [Parameter(Mandatory)][string]$DesktopStartedAtUtc,
    [Parameter(Mandatory)][string]$DaemonStartedAtUtc,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$DesktopSha256,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$DaemonSha256,
    [ValidateRange(1, 30)][int]$DurationSeconds = 30,
    [ValidateRange(250, 2000)][int]$IntervalMilliseconds = 500,
    [ValidateNotNullOrEmpty()][string]$Scenario = 'Visible Devices page; no paired or online peers, discovery enabled, no active jobs. UI placement and conditions confirmed by operator.',
    [string]$OutputPath = '.artifacts/windows-ui-process-sample.json'
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This sampler requires Windows.' }
if ($DesktopProcessId -eq $DaemonProcessId) { throw 'Desktop and daemon IDs must differ.' }

function Get-SampleProcess {
    param([int]$SampleProcessId)
    $sampleProcess = [System.Diagnostics.Process]::GetProcessById($SampleProcessId)
    try {
        $sampleProcess.Refresh()
        [pscustomobject]@{
            processId = $sampleProcess.Id
            startTimeUtc = $sampleProcess.StartTime.ToUniversalTime().ToString('o')
            executablePath = $sampleProcess.MainModule.FileName
            name = $sampleProcess.ProcessName
            cpuSeconds = $sampleProcess.TotalProcessorTime.TotalSeconds
            workingSetBytes = $sampleProcess.WorkingSet64
        }
    } finally { $sampleProcess.Dispose() }
}

$sampleRoots = @(
    [pscustomobject]@{ role = 'desktop'; processId = $DesktopProcessId; path = $DesktopPath; started = $DesktopStartedAtUtc; sha256 = $DesktopSha256 },
    [pscustomobject]@{ role = 'daemon'; processId = $DaemonProcessId; path = $DaemonPath; started = $DaemonStartedAtUtc; sha256 = $DaemonSha256 }
)
foreach ($sampleRoot in $sampleRoots) {
    $sampleRoot.path = (Get-Item -LiteralPath $sampleRoot.path).FullName
    $sampleRoot.sha256 = $sampleRoot.sha256.ToLowerInvariant()
    if ((Get-FileHash -LiteralPath $sampleRoot.path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $sampleRoot.sha256) {
        throw "The expected $($sampleRoot.role) executable hash does not match."
    }
    $sampleVerified = Get-SampleProcess $sampleRoot.processId
    if (-not [StringComparer]::OrdinalIgnoreCase.Equals($sampleVerified.executablePath, $sampleRoot.path)) {
        throw "The $($sampleRoot.role) process path does not match."
    }
    $sampleExpectedStart = [DateTime]::Parse($sampleRoot.started).ToUniversalTime()
    if ([DateTime]::Parse($sampleVerified.startTimeUtc).ToUniversalTime() -ne $sampleExpectedStart) {
        throw "The $($sampleRoot.role) process identity has changed."
    }
    $sampleRoot.started = $sampleVerified.startTimeUtc
}

$sampleClock = [System.Diagnostics.Stopwatch]::StartNew()
$sampleStartedAtUtc = [DateTime]::UtcNow.ToString('o')
$sampleRows = [System.Collections.Generic.List[object]]::new()
$sampleProcesses = @{}
$sampleChanges = [System.Collections.Generic.List[object]]::new()
$sampleErrors = [System.Collections.Generic.List[object]]::new()
$samplePreviousKeys = @()
$sampleCpuComplete = $true
$sampleMemoryComplete = $true
$sampleStoppedEarly = $false

do {
    $sampleObservations = [System.Collections.Generic.List[object]]::new()
    try {
        # Query no command lines. The tree union counts the daemon only once even
        # when the desktop launched it as a child.
        $sampleInventory = @(Get-CimInstance Win32_Process -OperationTimeoutSec 1 -Property ProcessId, ParentProcessId)
        $sampleTreeIds = [System.Collections.Generic.HashSet[int]]::new()
        foreach ($sampleRoot in $sampleRoots) { [void]$sampleTreeIds.Add($sampleRoot.processId) }
        do {
            $sampleAdded = $false
            foreach ($sampleEntry in $sampleInventory) {
                if ($sampleTreeIds.Contains([int]$sampleEntry.ParentProcessId)) {
                    if ($sampleTreeIds.Add([int]$sampleEntry.ProcessId)) { $sampleAdded = $true }
                }
            }
        } while ($sampleAdded)

        foreach ($sampleTreeId in $sampleTreeIds) {
            try {
                $sampleObservation = Get-SampleProcess $sampleTreeId
                $sampleMatchedRoot = @($sampleRoots | Where-Object { $_.processId -eq $sampleTreeId })
                if ($sampleMatchedRoot.Count -gt 0) {
                    if ($sampleObservation.startTimeUtc -ne $sampleMatchedRoot[0].started -or
                        -not [StringComparer]::OrdinalIgnoreCase.Equals($sampleObservation.executablePath, $sampleMatchedRoot[0].path)) {
                        throw 'Root identity changed.'
                    }
                }
                # Executable paths are used for verification but descendants' paths
                # are deliberately excluded from the saved measurement.
                $sampleObservations.Add($sampleObservation)
            } catch {
                $sampleErrors.Add([pscustomobject]@{ elapsedSeconds = $sampleClock.Elapsed.TotalSeconds; processId = $sampleTreeId; kind = 'process_unavailable_or_identity_changed' })
                $sampleCpuComplete = $false
                $sampleMemoryComplete = $false
                if ($sampleTreeId -eq $DesktopProcessId -or $sampleTreeId -eq $DaemonProcessId) { $sampleStoppedEarly = $true }
            }
        }
    } catch {
        $sampleErrors.Add([pscustomobject]@{ elapsedSeconds = $sampleClock.Elapsed.TotalSeconds; kind = 'process_inventory_unavailable' })
        $sampleCpuComplete = $false
        $sampleMemoryComplete = $false
        $sampleStoppedEarly = $true
    }

    $sampleElapsed = $sampleClock.Elapsed.TotalSeconds
    $sampleKeys = @()
    $sampleTotalWorkingSet = 0L
    $sampleTotalCpuDelta = 0.0
    foreach ($sampleObservation in $sampleObservations) {
        $sampleKey = "$($sampleObservation.processId)@$($sampleObservation.startTimeUtc)"
        $sampleKeys += $sampleKey
        $sampleTotalWorkingSet += $sampleObservation.workingSetBytes
        if (-not $sampleProcesses.ContainsKey($sampleKey)) {
            $sampleRole = 'desktop_descendant'
            if ($sampleObservation.processId -eq $DesktopProcessId) { $sampleRole = 'desktop' }
            if ($sampleObservation.processId -eq $DaemonProcessId) { $sampleRole = 'daemon' }
            $sampleProcesses[$sampleKey] = [ordered]@{
                processId = $sampleObservation.processId; startTimeUtc = $sampleObservation.startTimeUtc
                name = $sampleObservation.name; role = $sampleRole
                firstObservedElapsedSeconds = $sampleElapsed; lastObservedElapsedSeconds = $sampleElapsed
                firstCpuSeconds = $sampleObservation.cpuSeconds; lastCpuSeconds = $sampleObservation.cpuSeconds
                observedCpuDeltaSeconds = 0.0; observations = 0; peakWorkingSetBytes = 0L
            }
        }
        $sampleProcessState = $sampleProcesses[$sampleKey]
        $sampleCpuDelta = $sampleObservation.cpuSeconds - $sampleProcessState.lastCpuSeconds
        if ($sampleCpuDelta -lt 0) {
            $sampleErrors.Add([pscustomobject]@{ elapsedSeconds = $sampleElapsed; processId = $sampleObservation.processId; kind = 'cpu_counter_decreased' })
            $sampleCpuComplete = $false
            $sampleCpuDelta = 0.0
        }
        $sampleProcessState.observedCpuDeltaSeconds += $sampleCpuDelta
        $sampleTotalCpuDelta += $sampleCpuDelta
        $sampleProcessState.lastCpuSeconds = $sampleObservation.cpuSeconds
        $sampleProcessState.lastObservedElapsedSeconds = $sampleElapsed
        $sampleProcessState.observations++
        $sampleProcessState.peakWorkingSetBytes = [Math]::Max($sampleProcessState.peakWorkingSetBytes, $sampleObservation.workingSetBytes)
    }
    $sampleKeys = @($sampleKeys | Sort-Object)
    if ($sampleRows.Count -gt 0) {
        $sampleAddedKeys = @($sampleKeys | Where-Object { $_ -notin $samplePreviousKeys })
        $sampleRemovedKeys = @($samplePreviousKeys | Where-Object { $_ -notin $sampleKeys })
        if ($sampleAddedKeys.Count -gt 0 -or $sampleRemovedKeys.Count -gt 0) {
            $sampleChanges.Add([pscustomobject]@{ elapsedSeconds = $sampleElapsed; added = $sampleAddedKeys; removed = $sampleRemovedKeys })
            # Preserve already observed CPU for every identity, but never imply
            # that CPU before an addition or after a disappearance was measured.
            $sampleCpuComplete = $false
        }
    }
    $sampleRows.Add([pscustomobject]@{
        elapsedSeconds = $sampleElapsed; processCount = $sampleKeys.Count
        identities = $sampleKeys; totalWorkingSetBytes = $sampleTotalWorkingSet
        observedCpuDeltaSeconds = $sampleTotalCpuDelta
    })
    $samplePreviousKeys = $sampleKeys
    $sampleRemainingMilliseconds = ($DurationSeconds - $sampleClock.Elapsed.TotalSeconds) * 1000
    if ($sampleStoppedEarly -or $sampleRemainingMilliseconds -le 0) { break }
    Start-Sleep -Milliseconds ([int][Math]::Min($IntervalMilliseconds, [Math]::Ceiling($sampleRemainingMilliseconds)))
} while ($true)
$sampleClock.Stop()

$sampleMeasuredDuration = 0.0
$sampleWeightedWorkingSet = 0.0
for ($sampleIndex = 1; $sampleIndex -lt $sampleRows.Count; $sampleIndex++) {
    $sampleInterval = $sampleRows[$sampleIndex].elapsedSeconds - $sampleRows[$sampleIndex - 1].elapsedSeconds
    $sampleMeasuredDuration += $sampleInterval
    $sampleWeightedWorkingSet += $sampleInterval * ($sampleRows[$sampleIndex].totalWorkingSetBytes + $sampleRows[$sampleIndex - 1].totalWorkingSetBytes) / 2
}
$sampleCpuSum = 0.0
foreach ($sampleProcessState in $sampleProcesses.Values) { $sampleCpuSum += $sampleProcessState.observedCpuDeltaSeconds }
$sampleAverageMiB = $null
$sampleCpuPercent = $null
if ($sampleMeasuredDuration -gt 0) {
    $sampleAverageMiB = $sampleWeightedWorkingSet / $sampleMeasuredDuration / 1MB
    $sampleCpuPercent = 100 * $sampleCpuSum / $sampleMeasuredDuration
}
$samplePeakBytes = ($sampleRows | Measure-Object -Property totalWorkingSetBytes -Maximum).Maximum
$sampleStatus = 'completed'
if ($sampleStoppedEarly -or -not $sampleMemoryComplete -or -not $sampleCpuComplete) { $sampleStatus = 'incomplete' }
$sampleReceipt = [ordered]@{
    schemaVersion = 1; status = $sampleStatus; sourceRevision = (& git rev-parse HEAD)
    sourceDirty = (@(& git status --porcelain).Count -gt 0); atUtc = $sampleStartedAtUtc
    scenario = $Scenario
    roots = $sampleRoots; requestedDurationSeconds = $DurationSeconds
    measuredDurationSeconds = $sampleMeasuredDuration; elapsedWallSeconds = $sampleClock.Elapsed.TotalSeconds
    intervalMilliseconds = $IntervalMilliseconds; sampleCount = $sampleRows.Count
    averageSummedWorkingSetMiB = $sampleAverageMiB; peakSummedWorkingSetMiB = $samplePeakBytes / 1MB
    observedCpuDeltaSeconds = $sampleCpuSum; observedCpuPercentOfOneCore = $sampleCpuPercent
    cpuCoverageComplete = $sampleCpuComplete; workingSetSamplesComplete = $sampleMemoryComplete
    processSetChanges = $sampleChanges.ToArray(); errors = $sampleErrors.ToArray()
    processes = @($sampleProcesses.Values | ForEach-Object { [pscustomobject]$_ } | Sort-Object processId, startTimeUtc); samples = $sampleRows.ToArray()
    limitations = @(
        'One Windows process-tree sample under the stated operator-confirmed conditions; does not establish the ordinary paired-workload 250 MiB gate.'
        'Sum of process working sets counts shared resident pages repeatedly; it is not unique physical memory usage.'
        'CPU uses observed counter deltas keyed by PID and start time. Process additions, exits or unreadable counters make CPU coverage incomplete; accumulated observed work is retained.'
        'Processes which both start and exit between polls cannot be detected; stable sampled membership does not prove absence of such short-lived processes.'
        'Per-process observations are sequential. A final inventory operation may finish slightly after the requested window.'
        'Sampler and CIM-service overhead are excluded from target process CPU totals but may perturb the measured system.'
    )
}
$sampleReceipt | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $OutputPath -Encoding utf8
[pscustomobject]@{
    status = $sampleStatus; output = [IO.Path]::GetFullPath($OutputPath)
    durationSeconds = $sampleMeasuredDuration; samples = $sampleRows.Count
    averageSummedWorkingSetMiB = $sampleAverageMiB; peakSummedWorkingSetMiB = $samplePeakBytes / 1MB
    observedCpuPercentOfOneCore = $sampleCpuPercent; cpuCoverageComplete = $sampleCpuComplete
    processSetChanges = $sampleChanges.Count; processCount = $sampleProcesses.Count
} | ConvertTo-Json
