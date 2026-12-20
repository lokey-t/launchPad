param([int[]]$Counts=@(100,5000),[string]$Executable)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!$Executable){$Executable=Join-Path $root 'target/release/launchpad.exe'}
$variables=@('LAUNCHPAD_DATA_DIR','LAUNCHPAD_LOCAL_DIR','LAUNCHPAD_NO_REGISTER','LAUNCHPAD_PLUGIN_PACKAGES_DIR','LAUNCHPAD_SELF_TEST_DIR','LAUNCHPAD_PERF_COUNT','LAUNCHPAD_SELF_TEST_M5_ONLY','LAUNCHPAD_SELF_TEST_M7_ONLY','LAUNCHPAD_SELF_TEST_M8_ONLY')
$before=@{}
foreach($key in $variables){$before[$key]=[Environment]::GetEnvironmentVariable($key)}
try {
foreach($key in $variables){Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue}
$old=Get-Process -Name LaunchPad -ErrorAction SilentlyContinue | Where-Object {$_.Path -and (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $_.Path) 'runtime/LaunchPad.dll'))}
foreach ($process in $old){ Write-Output "Running C# PID $($process.Id) private MiB $([math]::Round($process.PrivateMemorySize64/1MB,2)), working set MiB $([math]::Round($process.WorkingSet64/1MB,2))" }
$dir=Join-Path $root "target/perf/$([guid]::NewGuid())"
$env:LAUNCHPAD_NO_REGISTER='1'
function Read-PerfNumber([string]$pattern) {
    if($log -notmatch $pattern){throw "Missing measurement $pattern"}
    return [double]::Parse($Matches[1],[Globalization.CultureInfo]::InvariantCulture)
}
$results=foreach($count in $Counts){
    if ($count -notin 100,5000){throw 'Use 100 or 5000 entries'}
    $out=Join-Path $dir $count
    New-Item -Path $out -ItemType Directory | Out-Null
    $env:LAUNCHPAD_DATA_DIR=Join-Path $out 'config'
    $env:LAUNCHPAD_LOCAL_DIR=Join-Path $out 'cache'
    $env:LAUNCHPAD_PLUGIN_PACKAGES_DIR=Join-Path $out "packages"
    $env:LAUNCHPAD_SELF_TEST_DIR=$out
    $env:LAUNCHPAD_PERF_COUNT="$count"
    New-Item -Path $env:LAUNCHPAD_DATA_DIR -ItemType Directory | Out-Null
    $items=foreach($i in 1..$count){
        @{kind='app';Id=([guid]::NewGuid().ToString('N'));Name="App $i";Path=(Join-Path $env:WINDIR 'System32/notepad.exe')}
    }
    @{Categories=@(@{Id='test';Name='Benchmark';Entries=$items});AnimationMode='Off';HideOnFocusLost=$false;OnboardingPending=$false} | ConvertTo-Json -Depth 8 -Compress | Set-Content -LiteralPath (Join-Path $env:LAUNCHPAD_DATA_DIR 'config.json') -Encoding utf8
    $proc=Start-Process -WindowStyle Hidden -FilePath $Executable -ArgumentList '--self-test' -PassThru
    if (!$proc.WaitForExit(120000)){throw 'Self-test timed out'}
    if ($proc.ExitCode -ne 0){throw "Self-test failed $($proc.ExitCode)"}
    $log=Get-Content (Join-Path $out 'selftest_report.txt') -Raw
    if((Read-PerfNumber 'bench_5k_drag_final_entries=(\d+)') -ne $count){throw 'Fixture size mismatch'}
    if ((Read-PerfNumber 'hidden_30s_ui_delta=(\d+)') -ne 0) {throw "Unexpected hidden redraws, see $out"}
    [pscustomobject]@{
        Entries=$count
        ColdMs=Read-PerfNumber 'first_frame_ms=([\d.]+)'
        WakeMs=Read-PerfNumber 'wake_frame_ms=([\d.]+)'
        VisibleMiB=Read-PerfNumber 'visible_mem: PrivateUsage=([\d.]+)'
        VisiblePrivateWS=Read-PerfNumber 'visible_mem: .*PrivateWS=([\d.]+)'
        HiddenMiB=Read-PerfNumber 'hidden_mem: PrivateUsage=([\d.]+)'
        HiddenPrivateWS=Read-PerfNumber 'hidden_mem: .*PrivateWS=([\d.]+)'
        HiddenCPUus=Read-PerfNumber 'hidden_30s_cpu_us=(\d+)'
        Redraws5s=Read-PerfNumber 'idle_5s=(\d+)'
        Scroll50=Read-PerfNumber 'scroll_p50_ms=([\d.]+)'
        Scroll95=Read-PerfNumber 'scroll_p95_ms=([\d.]+)'
        Drag50=Read-PerfNumber 'drag_p50_ms=([\d.]+)'
        Drag95=Read-PerfNumber 'drag_p95_ms=([\d.]+)'
    }
}
$results | Export-Csv (Join-Path $dir 'perf.csv')
$results | Format-Table -Property * -AutoSize | Out-String -Width 240
Write-Output $dir
} finally {
    foreach($key in $variables){
        if ($null -eq $before[$key]) {Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue}
        else {[Environment]::SetEnvironmentVariable($key,$before[$key])}
    }
}
