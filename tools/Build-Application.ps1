param(
    [string]$Dotnet = 'dotnet',
    [ValidateSet('win-x64','win-arm64','win-x86')][string]$Runtime = 'win-x64',
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
if (!$OutputDirectory) {
    $OutputDirectory = Join-Path $root ('bin/Application/' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
}
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Output directory already exists. Choose a new directory to preserve existing builds.' }
& $Dotnet publish (Join-Path $root 'LaunchPad.csproj') -c Release -r $Runtime --self-contained true -p:PublishSingleFile=false -p:DebugType=embedded -p:OrganizePublishLayout=true "-p:RestoreConfigFile=$root/Tests/NuGet.Config" -o $output
if ($LASTEXITCODE -ne 0) { throw 'Application publish failed.' }
# Moving native dependencies can leave empty parent directories behind.
# Remove only empty directories, without recursive deletion.
Get-ChildItem -LiteralPath $output -Directory -Recurse | Sort-Object { $_.FullName.Length } -Descending | ForEach-Object {
    if (@(Get-ChildItem -LiteralPath $_.FullName -Force).Count -eq 0) {
        [IO.Directory]::Delete($_.FullName, $false)
    }
}
$topFiles = @(Get-ChildItem -LiteralPath $output -File)
$topDirectories = @(Get-ChildItem -LiteralPath $output -Directory)
if ($topFiles.Count -ne 1 -or $topFiles[0].Name -ne 'LaunchPad.exe' -or $topDirectories.Count -ne 1 -or $topDirectories[0].Name -ne 'runtime') {
    throw 'Unexpected application directory layout.'
}
foreach ($name in @('LaunchPad.dll','LaunchPad.deps.json','LaunchPad.runtimeconfig.json','hostfxr.dll','hostpolicy.dll','coreclr.dll')) {
    if (!(Test-Path -LiteralPath (Join-Path $output "runtime/$name") -PathType Leaf)) { throw "Missing runtime file: $name" }
}
Write-Output "Application ready: $output"
