param([Parameter(Mandatory)][string]$Version,[string]$BaseDirectory,[string]$MakeNsis)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ($Version -notmatch '^\d+\.\d+(\.\d+)?$'){throw 'Use a numeric version'}
$numeric=if ($Version.Split('.').Count -eq 2) {"$Version.0.0"}else{"$Version.0"}
$workspace=(Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw)
if ($workspace -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"' -or "$($Matches[1]).0" -ne $numeric){throw 'Cargo version mismatch'}
$exe=(& (Join-Path $PSScriptRoot 'Build-LaunchPad.ps1') | Select-Object -Last 1)
if ((Get-Item -LiteralPath $exe).VersionInfo.FileVersion -ne $numeric){throw 'EXE version mismatch'}
$output=Join-Path $root "target/releases/v$Version"
if (Test-Path -LiteralPath $output){$output="$output-$([guid]::NewGuid().ToString('N').Substring(0,8))"}
$publish=Join-Path $output 'publish'
New-Item -ItemType Directory -Path $publish | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $publish 'LaunchPad.exe')
$loader=Join-Path (Split-Path -Parent $exe) 'WebView2Loader.dll'
if (Test-Path -LiteralPath $loader){Copy-Item -LiteralPath $loader -Destination $publish}
$prefix="LaunchPad-v$Version-win-x64"
$full=Join-Path $output "$prefix.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($publish,$full)
Copy-Item -LiteralPath $full -Destination (Join-Path $output "$prefix-framework-dependent.zip")
if ($BaseDirectory){& (Join-Path $PSScriptRoot 'New-UpdateAssets.ps1') -PublishDirectory $publish -BaseDirectory $BaseDirectory -OutputDirectory $output}
if (!$MakeNsis) {
    $command=Get-Command makensis -ErrorAction SilentlyContinue
    if ($command){$MakeNsis=$command.Source}
    else{
        foreach ($relative in @('../bin/BuildTools/nsis-3.12/makensis.exe','../bin/release-source-v0.99/bin/BuildTools/nsis-3.12/makensis.exe')){
            if (Test-Path -LiteralPath (Join-Path $root $relative)){$MakeNsis=(Resolve-Path (Join-Path $root $relative)).Path;break}
        }
    }
}
if ($MakeNsis) {
    $icon=(Resolve-Path (Join-Path $root '../Assets/app.ico')).Path
    $setup=Join-Path $output "$prefix-setup.exe"
    & $MakeNsis /V2 /INPUTCHARSET UTF8 "-DVERSION=$Version" "-DNUMERIC=$numeric" "-DICON=$icon" "-DPAYLOAD=$publish" "-DOUTPUT=$setup" (Join-Path $root 'installer/LaunchPad.nsi')
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $setup)){throw 'NSIS failed'}
} else {Write-Warning 'NSIS unavailable, setup not generated'}
$checksums=Get-ChildItem -LiteralPath $output -File | Sort-Object Name | ForEach-Object {
    "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $($_.Name)"
}
$checksums | Set-Content -LiteralPath (Join-Path $output "LaunchPad-v$Version-sha256.txt") -Encoding ascii
$checksums | Set-Content -LiteralPath (Join-Path $output "SHA256SUMS.txt") -Encoding ascii
Write-Output $output
