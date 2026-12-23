param(
    [int]$DurationSeconds = 30,
    [int]$SampleMilliseconds = 500,
    [int]$ProcessId = 0,
    [string]$Output = ""
)

$ErrorActionPreference = "Stop"
if ($ProcessId -eq 0) {
    $process = Get-Process wcmusic-desktop -ErrorAction Stop | Sort-Object StartTime -Descending | Select-Object -First 1
    $ProcessId = $process.Id
}

$process = Get-Process -Id $ProcessId -ErrorAction Stop
$logicalProcessors = [Environment]::ProcessorCount
$samples = [System.Collections.Generic.List[object]]::new()
$started = Get-Date
$previousCpu = $process.TotalProcessorTime
$previousAt = $started

while (((Get-Date) - $started).TotalSeconds -lt $DurationSeconds) {
    Start-Sleep -Milliseconds $SampleMilliseconds
    try { $process.Refresh() } catch { break }
    $now = Get-Date
    $cpuDelta = ($process.TotalProcessorTime - $previousCpu).TotalMilliseconds
    $wallDelta = ($now - $previousAt).TotalMilliseconds
    $cpuPercent = if ($wallDelta -gt 0) { 100.0 * $cpuDelta / $wallDelta / $logicalProcessors } else { 0.0 }
    $samples.Add([pscustomobject]@{
        timestamp = $now.ToString("o")
        cpu_percent = [math]::Round($cpuPercent, 3)
        private_mb = [math]::Round($process.PrivateMemorySize64 / 1MB, 3)
        working_set_mb = [math]::Round($process.WorkingSet64 / 1MB, 3)
        threads = $process.Threads.Count
        handles = $process.HandleCount
    })
    $previousCpu = $process.TotalProcessorTime
    $previousAt = $now
}

$result = [pscustomobject]@{
    process_id = $ProcessId
    duration_seconds = $DurationSeconds
    sample_milliseconds = $SampleMilliseconds
    logical_processors = $logicalProcessors
    samples = $samples
    summary = [pscustomobject]@{
        cpu_avg_percent = [math]::Round(($samples | Measure-Object cpu_percent -Average).Average, 3)
        cpu_peak_percent = [math]::Round(($samples | Measure-Object cpu_percent -Maximum).Maximum, 3)
        private_start_mb = $samples[0].private_mb
        private_end_mb = $samples[$samples.Count - 1].private_mb
        private_peak_mb = [math]::Round(($samples | Measure-Object private_mb -Maximum).Maximum, 3)
        working_set_start_mb = $samples[0].working_set_mb
        working_set_end_mb = $samples[$samples.Count - 1].working_set_mb
        working_set_peak_mb = [math]::Round(($samples | Measure-Object working_set_mb -Maximum).Maximum, 3)
    }
}

$json = $result | ConvertTo-Json -Depth 6
if ($Output) {
    $parent = Split-Path -Parent $Output
    if ($parent) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    Set-Content -LiteralPath $Output -Value $json -Encoding UTF8
}
$json
