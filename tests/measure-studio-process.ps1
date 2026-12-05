param(
    [Parameter(Mandatory)] [int] $StudioProcessId,
    [Parameter(Mandatory)] [string] $Executable,
    [switch] $Sample
)

$ErrorActionPreference = 'Stop'
$studio = Get-Process -Id $StudioProcessId
if ($studio.Path -ne $Executable) { throw 'The recorded process is not the measured Studio executable' }
$profile = Join-Path (Split-Path -Parent $Executable) 'WebView2'
function Get-TreeProcesses {
    $browserPids = @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($profile, [StringComparison]::OrdinalIgnoreCase) } |
        Select-Object -ExpandProperty ProcessId)
    Get-Process -Id ($browserPids + $StudioProcessId) -ErrorAction SilentlyContinue
}

if ($Sample) {
    $before = Get-TreeProcesses
    $cpuBefore = ($before | Measure-Object CPU -Sum).Sum
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Milliseconds 1000
    $after = Get-TreeProcesses
    $cpuAfter = ($after | Measure-Object CPU -Sum).Sum
    $elapsed = $watch.Elapsed.TotalSeconds
    $processIds = @($after.Id)
    $workingSets = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $_.IDProcess -in $processIds })
    [pscustomobject]@{
        Processes = @($after).Count
        WebView2Processes = @($after | Where-Object { $_.ProcessName -eq 'msedgewebview2' }).Count
        WorkingSetBytes = ($after | Measure-Object WorkingSet64 -Sum).Sum
        PrivateWorkingSetBytes = if (@($workingSets).Count -eq $processIds.Count) { ($workingSets | Measure-Object WorkingSetPrivate -Sum).Sum }
        PrivateBytes = ($after | Measure-Object PrivateMemorySize64 -Sum).Sum
        OneCoreCpuPercent = [Math]::Round([Math]::Max(0, $cpuAfter - $cpuBefore) * 100 / $elapsed, 2)
        CpuSampleSeconds = [Math]::Round($elapsed, 3)
    } | ConvertTo-Json -Compress
}

$studio.Refresh()
if (-not $studio.CloseMainWindow() -or -not $studio.WaitForExit(10000)) { throw 'Studio did not exit through its native window' }
$shutdown = [Diagnostics.Stopwatch]::StartNew()
while (Get-TreeProcesses) {
    if ($shutdown.Elapsed.TotalSeconds -ge 10) { throw 'An app-specific WebView2 process did not exit' }
    Start-Sleep -Milliseconds 150
}
