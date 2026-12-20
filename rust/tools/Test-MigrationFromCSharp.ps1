param([string]$PublishDirectory,[string]$LegacyDirectory)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!$PublishDirectory){$PublishDirectory=Join-Path $root 'target/release'}
if (!$LegacyDirectory){
    $apps=Join-Path $root '../bin/Application'
    if(Test-Path -LiteralPath $apps){
        $LegacyDirectory=Get-ChildItem -LiteralPath $apps -Directory | Where-Object {Test-Path -LiteralPath (Join-Path $_.FullName 'runtime/LaunchPad.dll')} | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
}
$test=Join-Path $root "target/migration/$([guid]::NewGuid())"
$app=Join-Path $test 'install'
$data=Join-Path $test 'data'
New-Item -ItemType Directory -Path $app,$data | Out-Null
if ($LegacyDirectory){
    Copy-Item -LiteralPath (Join-Path $LegacyDirectory 'runtime') -Destination $app -Recurse
    Copy-Item -LiteralPath (Join-Path $LegacyDirectory 'LaunchPad.exe') -Destination $app
}else{
    New-Item -ItemType Directory -Path (Join-Path $app 'runtime') | Out-Null
    foreach ($marker in @('LaunchPad.dll','coreclr.dll')){[IO.File]::WriteAllText((Join-Path $app "runtime/$marker"),'fixture')}
}
$cfg=Join-Path $data 'config.json'
[IO.File]::WriteAllText($cfg,'{"Categories":[],"FutureSetting":"preserved","AutoBackup":false}')
$hash=(Get-FileHash -LiteralPath $cfg).Hash
[IO.File]::WriteAllText((Join-Path $app 'LaunchPad.deps.json'),'old')
[IO.File]::WriteAllText((Join-Path $app 'other.deps.json'),'keep')
Copy-Item -LiteralPath (Join-Path $PublishDirectory 'LaunchPad.exe') -Destination $app -Force
$env:LAUNCHPAD_DATA_DIR=$data
$env:LAUNCHPAD_LOCAL_DIR=Join-Path $test 'local'
$env:LAUNCHPAD_NO_REGISTER='1'
$p=Start-Process -FilePath (Join-Path $app 'LaunchPad.exe') -ArgumentList '--verify-migration' -PassThru -WindowStyle Hidden -Wait
if ($p.ExitCode -ne 0 -or (Test-Path -LiteralPath (Join-Path $app 'runtime')) -or (Test-Path -LiteralPath (Join-Path $app 'LaunchPad.deps.json'))){throw 'Legacy cleanup failed'}
if (!(Test-Path -LiteralPath (Join-Path $app 'other.deps.json')) -or (Get-FileHash -LiteralPath $cfg).Hash -ne $hash){throw 'Configuration or unknown file changed'}
if (!(Get-Content -LiteralPath (Join-Path $data 'update-result.json') -Raw | ConvertFrom-Json).Success){throw 'Missing success record'}
Write-Output "PASS migration, configuration preserved, unknown files retained. Legacy=$LegacyDirectory Test=$test"
