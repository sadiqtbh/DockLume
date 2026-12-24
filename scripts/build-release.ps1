param([string]$OutputDirectory = (Join-Path $PSScriptRoot '../dist-release'))
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'release-env.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$out=[IO.Path]::GetFullPath($OutputDirectory)
$payload=Join-Path $out 'Docklume-portable'
New-Item -ItemType Directory -Force $payload,(Join-Path $root 'target/build-temp') | Out-Null
$env:TEMP=Join-Path $root 'target/build-temp'; $env:TMP=$env:TEMP
Push-Location (Join-Path $root 'apps/settings')
try { & npm.cmd ci; if($LASTEXITCODE){throw 'npm ci failed'}; & npm.cmd run build; if($LASTEXITCODE){throw 'Frontend build failed'}; Get-ChildItem dist -Recurse -Filter *.map | Remove-Item -Force } finally {Pop-Location}
Push-Location $root
try {
 & cargo +stable-x86_64-pc-windows-gnu test -p docklume-config -p docklume-core -p docklume-imaging -p docklume-shell -p docklume -p docklume-settings
 if($LASTEXITCODE){throw 'Tests failed'}
 & cargo +stable-x86_64-pc-windows-gnu build --release -p docklume -p docklume-settings
 if($LASTEXITCODE){throw 'Native build failed'}
} finally {Pop-Location}
& (Join-Path $PSScriptRoot 'build-island.ps1') -PrefixMaps $script:CppPrefixMaps
foreach($name in @('docklume.exe','docklume-settings.exe','docklume-island.exe')) {Copy-Item -LiteralPath (Join-Path $root "target/release/$name") -Destination $payload -Force}
$loader=Get-ChildItem -LiteralPath (Join-Path $root 'target/release') -Filter WebView2Loader.dll -Recurse | Where-Object {$_.FullName -match 'x64|target\\release\\WebView2Loader'} | Select-Object -First 1
if(!$loader){throw 'WebView2Loader.dll missing: supply the x64 WebView2 SDK loader in target/release.'}
Copy-Item -LiteralPath $loader.FullName -Destination $payload -Force
Remove-Item -LiteralPath (Join-Path $payload 'README.md') -ErrorAction SilentlyContinue
foreach($name in @('LICENSE','THIRD-PARTY-NOTICES.txt')) {Copy-Item -LiteralPath (Join-Path $root $name) -Destination $payload -Force}
$csc=Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$compilerArgs=@('/nologo','/target:winexe','/optimize+','/debug-',"/out:$(Join-Path $out 'Docklume.exe')","/win32icon:$(Join-Path $root 'assets/brand/docklume.ico')",'/reference:System.Windows.Forms.dll',(Join-Path $root 'launcher/CombinedLauncher.cs'))
foreach($name in @('docklume.exe','docklume-settings.exe','docklume-island.exe','WebView2Loader.dll','LICENSE','THIRD-PARTY-NOTICES.txt')) {$compilerArgs+="/resource:$(Join-Path $payload $name),$name"}
& $csc @compilerArgs
if($LASTEXITCODE){throw 'Combined launcher build failed'}
Test-ReleasePayload (@(Get-ChildItem -LiteralPath $payload -File | ForEach-Object FullName) + (Join-Path $out 'Docklume.exe'))
Get-FileHash -Algorithm SHA256 (Join-Path $out 'Docklume.exe')
