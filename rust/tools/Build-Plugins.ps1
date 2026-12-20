param(
    [string]$Python = 'python',
    [string]$Cargo = 'cargo',
    [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
$rustRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$examplesDir = Join-Path $rustRoot 'examples/plugins'
$outDir = Join-Path $rustRoot 'target/plugins'
$buildRoot = Join-Path $rustRoot 'target/plugins-build'
$packageScript = Join-Path $rustRoot '../docs/skills/launchpad-plugin-migration/scripts/package_plugin.py'
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

$names = @('calculator', 'pathtools', 'categorydesk', 'creative-icon-effects', 'neumorphic-icons')
foreach ($name in $names) {
    $source = Join-Path $examplesDir $name
    if (-not (Test-Path (Join-Path $source 'plugin.json'))) { throw "Missing plugin.json in $source" }
    $manifest = Get-Content -Raw -Encoding UTF8 (Join-Path $source 'plugin.json') | ConvertFrom-Json
    $stage = Join-Path $buildRoot ("stage-" + $manifest.id)
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item -LiteralPath (Join-Path $source 'plugin.json') -Destination $stage
    $icon = $manifest.icon
    if ($icon) { Copy-Item -LiteralPath (Join-Path $source $icon) -Destination $stage }

    $runtime = if ($manifest.runtime) { $manifest.runtime } else { 'native' }
    if ($runtime -eq 'native') {
        if (-not $NoBuild) {
            $targetDir = Join-Path $buildRoot $name
            & $Cargo build --release --offline --manifest-path (Join-Path $source 'Cargo.toml') --target-dir $targetDir
            if ($LASTEXITCODE -ne 0) { throw "Failed to build Rust example $name" }
        }
        $exe = Join-Path (Join-Path $buildRoot $name) ('release/' + $manifest.executable)
        if (-not (Test-Path $exe)) { throw "Missing built executable $exe" }
        Copy-Item -LiteralPath $exe -Destination $stage
    }
    if ($manifest.pages) {
        foreach ($page in $manifest.pages) {
            $entry = $page.entry
            Copy-Item -LiteralPath (Join-Path $source $entry) -Destination $stage
        }
    }
    $outFile = Join-Path $outDir ($manifest.id + '.qdtplugin')
    if (Test-Path $outFile) { Remove-Item -Force $outFile }
    & $Python $packageScript $stage $outFile
    if ($LASTEXITCODE -ne 0) { throw "Packaging failed for $name" }
}
Write-Output "Plugin packages: $outDir"
Get-ChildItem -Path $outDir -Filter *.qdtplugin | ForEach-Object { Write-Output $_.FullName }
