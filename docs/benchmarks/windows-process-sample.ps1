# SPDX-License-Identifier: GPL-3.0-only
param(
    [Parameter(Mandatory = $true)][int]$ProcessId,
    [Parameter(Mandatory = $true)][string]$ExpectedExecutable,
    [ValidateRange(1, 60)][int]$Seconds = 30
)
$ErrorActionPreference = 'Stop'
$expectedPath = [IO.Path]::GetFullPath($ExpectedExecutable)
$first = Get-Process -Id $ProcessId
if (-not [StringComparer]::OrdinalIgnoreCase.Equals($first.Path, $expectedPath)) {
    throw 'The benchmark may sample only its exact spawned executable.'
}
$processStarted = $first.StartTime
$initialCpu = $first.CPU
$timer = [Diagnostics.Stopwatch]::StartNew()
$samples = [Collections.Generic.List[object]]::new()
for ($index = 0; $index -lt $Seconds; $index++) {
    Start-Sleep -Seconds 1
    $sample = Get-Process -Id $ProcessId
    if ($sample.StartTime -ne $processStarted -or -not [StringComparer]::OrdinalIgnoreCase.Equals($sample.Path, $expectedPath)) {
        throw 'The sampled process changed during the benchmark.'
    }
    $samples.Add([pscustomobject]@{
        elapsedSeconds = $timer.Elapsed.TotalSeconds
        workingSetBytes = $sample.WorkingSet64
        cpuSeconds = $sample.CPU
    })
}
$timer.Stop()
$memory = $samples | Measure-Object -Property workingSetBytes -Average -Maximum
[pscustomobject]@{
    durationSeconds = $timer.Elapsed.TotalSeconds
    samples = $samples.Count
    cpuPercentOfOneCore = 100 * ($sample.CPU - $initialCpu) / $timer.Elapsed.TotalSeconds
    averageWorkingSetMiB = $memory.Average / 1MB
    peakWorkingSetMiB = $memory.Maximum / 1MB
    rawSamples = $samples.ToArray()
} | ConvertTo-Json -Depth 4
