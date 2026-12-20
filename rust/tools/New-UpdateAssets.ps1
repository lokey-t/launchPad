param([Parameter(Mandatory)][string]$PublishDirectory,[Parameter(Mandatory)][string]$BaseDirectory,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
function Get-NativeDisplayVersion([string]$Directory) {
    $ver=[version](Get-Item -LiteralPath (Join-Path $Directory 'LaunchPad.exe')).VersionInfo.FileVersion
    if ($ver.Major -lt 2 -or (Test-Path (Join-Path $Directory 'runtime/LaunchPad.dll'))) {throw 'Use a native baseline'}
    if ($ver.Revision -gt 0) {return $ver.ToString(4)}
    if ($ver.Build -gt 0) {return $ver.ToString(3)}
    return $ver.ToString(2)
}
$base=Get-NativeDisplayVersion $BaseDirectory
$target=Get-NativeDisplayVersion $PublishDirectory
if ([version]$base -ge [version]$target) {throw 'The baseline must be older than the release'}
$files=@()
$paths=@()
foreach ($name in @('LaunchPad.exe','WebView2Loader.dll')) {
    $file=Join-Path $PublishDirectory $name
    if (!(Test-Path -LiteralPath $file)){continue}
    $sum=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    $files+=@{Path=$name; Size=(Get-Item -LiteralPath $file).Length; Sha256=$sum}
    $previous=Join-Path $BaseDirectory $name
    if (!(Test-Path -LiteralPath $previous) -or (Get-FileHash -LiteralPath $previous -Algorithm SHA256).Hash -ne $sum) { $paths+=$name }
}
if (!$paths.Count){throw 'No changed files'}
$asset="LaunchPad-delta-$base-to-$target-win-x64-native.zip"
$zipPath=Join-Path $OutputDirectory $asset
$zip=[IO.Compression.ZipFile]::Open($zipPath,[IO.Compression.ZipArchiveMode]::Create)
try {
    foreach($name in $paths){
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $PublishDirectory $name),$name)
    }
} finally {$zip.Dispose()}
$bundle=@{Asset=$asset; Size=(Get-Item $zipPath).Length; Sha256=(Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant(); Paths=$paths}
@{Format=2; Version=$target; BaseVersion=$base; Runtime='win-x64'; Flavor='native'; Files=$files; Bundle=$bundle} | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $OutputDirectory 'LaunchPad-update-bundle-win-x64-native.json') -Encoding UTF8
