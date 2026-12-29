[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Executable,
    [Parameter(Mandatory)] [string] $RunDirectory,
    [string] $ChromeExecutable,
    [ValidateRange(1, 10)] [int] $Repeats = 3,
    [ValidateRange(2, 60)] [int] $SampleSeconds = 5
)
$ErrorActionPreference = 'Stop'
$Executable = (Resolve-Path -LiteralPath $Executable).Path
if ($ChromeExecutable) { $ChromeExecutable = (Resolve-Path -LiteralPath $ChromeExecutable).Path }
$RunDirectory = (New-Item -ItemType Directory -Force -Path $RunDirectory).FullName
$run = New-Item -ItemType Directory -Path (Join-Path $RunDirectory ([guid]::NewGuid().ToString()))

function Get-ProcessTreeSample([int] $RootProcessId) {
    $rows = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,UserModeTime,KernelModeTime,PrivatePageCount
    $ids = [Collections.Generic.HashSet[int]]::new()
    $pending = [Collections.Generic.Queue[int]]::new()
    $pending.Enqueue($RootProcessId)
    while ($pending.Count -gt 0) {
        $current = $pending.Dequeue()
        if ($ids.Add($current)) {
            foreach ($child in $rows.Where({ $_.ParentProcessId -eq $current })) {
                $pending.Enqueue([int] $child.ProcessId)
            }
        }
    }
    $processes = @($rows.Where({ $ids.Contains([int] $_.ProcessId) }))
    $cpu = @{}
    foreach ($process in $processes) {
        $cpu[[int] $process.ProcessId] = ( [double] $process.UserModeTime + [double] $process.KernelModeTime ) / 10000000
    }
    [pscustomobject] @{
        Cpu = $cpu
        Bytes = ($processes | Measure-Object PrivatePageCount -Sum).Sum
        Count = $processes.Count
    }
}

function Measure-Browser($Process, [string] $Scenario, [int] $Iteration) {
    $first = Get-ProcessTreeSample $Process.Id
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $SampleSeconds
    $last = Get-ProcessTreeSample $Process.Id
    $elapsed = $clock.Elapsed.TotalSeconds
    if ($Process.HasExited -or $last.Count -lt 2) { throw "Prozessbaum unvollständig: $Scenario" }
    $cpu = 0.0
    foreach ($processId in $last.Cpu.Keys) {
        if ($first.Cpu.ContainsKey($processId)) { $cpu += [Math]::Max(0.0, $last.Cpu[$processId] - $first.Cpu[$processId]) }
        else { $cpu += $last.Cpu[$processId] }
    }
    [pscustomobject] @{
        Iteration = $Iteration
        Scenario = $Scenario
        PrivateMiB = [Math]::Round($last.Bytes / 1MB, 1)
        CpuMsPerSecond = [Math]::Round(1000 * $cpu / $elapsed, 1)
        Processes = $last.Count
        SwitchMs = $null
    }
}

function Invoke-Chrome([int] $Iteration) {
    $profile = (New-Item -ItemType Directory -Path (Join-Path $run.FullName "$Iteration-chrome-profile")).FullName
    # Isoliertes Profil mit aktiviertem Speichersparmodus.
    '{"performance_tuning":{"high_efficiency_mode":{"state":2,"aggressiveness":1}}}' |
        Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'Local State')
    $html = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'src/page.html')
    $urls = foreach ($number in 1..21) {
        $path = Join-Path $profile "tab-$number.html"
        $html.Replace('__TAB__', "$number") | Set-Content -Encoding utf8 -LiteralPath $path
        '"' + ([uri] $path).AbsoluteUri + '"'
    }
    $arguments = @('--user-data-dir="' + $profile + '"', '--no-first-run', '--no-default-browser-check', '--new-window') + $urls
    $process = Start-Process -FilePath $ChromeExecutable -ArgumentList $arguments -WindowStyle Hidden -PassThru
    try {
        Start-Sleep -Seconds 12
        $result = Measure-Browser $process 'chrome-21' $Iteration
        $state = Get-Content -Raw -LiteralPath (Join-Path $profile 'Local State') | ConvertFrom-Json
        if ($state.performance_tuning.high_efficiency_mode.state -ne 2) {
            throw 'Chrome hat den Speichersparmodus im Testprofil nicht beibehalten.'
        }
        $result
    } finally {
        if (!$process.HasExited) {
            if (!$process.CloseMainWindow() -or !$process.WaitForExit(5000)) {
                Stop-Process -Id $process.Id -ErrorAction SilentlyContinue
            }
        }
        $process.Dispose()
    }
}

function Invoke-Scenario([string] $Scenario, [int] $Iteration) {
    $prefix = Join-Path $run.FullName "$Iteration-$Scenario"
    $process = Start-Process -FilePath $Executable -ArgumentList @('"' + $prefix + '-profile"', $Scenario, ($SampleSeconds + 8)) -WindowStyle Hidden -PassThru -RedirectStandardOutput "$prefix.log" -RedirectStandardError "$prefix.err"
    try {
        $limit = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($process.HasExited -or $limit.Elapsed.TotalSeconds -gt 45) {
                throw "Start fehlgeschlagen: $Scenario. Details: $prefix.err"
            }
            Start-Sleep -Milliseconds 150
            $ready = Select-String -LiteralPath "$prefix.log" -Pattern '^ready tabs=' -Quiet
        } until ($ready)

        if ($Scenario -eq 'switch') {
            if (!$process.WaitForExit(($SampleSeconds + 22) * 1000)) { throw 'Tabwechsel hat das Zeitlimit überschritten.' }
            $match = Select-String -LiteralPath "$prefix.log" -Pattern '^switched tab=2 ms=(\d+)$'
            if (!$match) { throw "Tab 2 blieb ohne JavaScript-Rückmeldung. Details: $prefix.err" }
            return [pscustomobject] @{ Iteration=$Iteration; Scenario=$Scenario; PrivateMiB=$null; CpuMsPerSecond=$null; Processes=$null; SwitchMs=[int] $match.Matches[0].Groups[1].Value }
        }
        Start-Sleep -Seconds 2
        $sample = Measure-Browser $process $Scenario $Iteration
        if (!$process.WaitForExit(15000) -or $process.ExitCode -ne 0) { throw "Browser wurde nicht sauber beendet: $Scenario" }
        $sample
    } finally {
        if (!$process.HasExited) { Stop-Process -Id $process.Id -ErrorAction SilentlyContinue }
        $process.Dispose()
    }
}

$results = foreach ($iteration in 1..$Repeats) {
    foreach ($scenario in 'single', 'loaded', 'sleeping', 'minimized', 'switch') {
        Invoke-Scenario $scenario $iteration
    }
    if ($ChromeExecutable) { Invoke-Chrome $iteration }
}
$results | Export-Csv -Encoding utf8 -NoTypeInformation (Join-Path $RunDirectory 'measurements.csv')
$results | Format-Table -AutoSize
