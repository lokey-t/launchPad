param([switch]$DebugBuild)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $options = @('build', '--offline', '--locked', '--message-format=json-render-diagnostics', '-p', 'launchpad')
    if (-not $DebugBuild) { $options += '--release' }
    $exe = $null
    $loaderDir = $null
    cargo @options | ForEach-Object {
        $message = $_ | ConvertFrom-Json
        if ($message.reason -eq 'build-script-executed' -and $message.package_id -match 'webview2-com-sys') {
            $loaderDir = $message.linked_paths | Where-Object { $_ -like 'native=*' } | Select-Object -First 1
        }
        if ($message.reason -eq 'compiler-artifact' -and $message.target.name -eq 'launchpad' -and $message.executable) {
            $exe = $message.executable
        }
    }
    if ($LASTEXITCODE -ne 0 -or -not $exe) { throw 'LaunchPad build failed.' }
    $triple = if ($env:CARGO_BUILD_TARGET) { $env:CARGO_BUILD_TARGET } else {
        ((rustc -vV | Select-String '^host: ').Line -replace '^host: ', '')
    }
    if ($triple -like '*-windows-gnu*') {
        if (-not $loaderDir) { throw 'Cargo did not report the WebView2 SDK loader path.' }
        $dll = Join-Path ($loaderDir -replace '^native=', '') 'WebView2Loader.dll'
        Copy-Item -LiteralPath $dll -Destination (Split-Path -Parent $exe) -Force
    }
    Write-Output $exe
} finally {
    Pop-Location
}
