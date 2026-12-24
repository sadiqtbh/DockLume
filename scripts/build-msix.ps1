<#
 Builds the Microsoft Store package of Docklume: an unsigned .msix (Store
 upload; the Store signs it) and a .msixupload wrapping it.

 -BinaryDirectory  folder with docklume.exe, docklume-settings.exe,
                   docklume-island.exe and WebView2Loader.dll (the
                   Docklume-portable folder made by build-release.ps1).
 -ToolsDirectory   folder with makeappx.exe and makepri.exe (Windows SDK
                   bin\<version>\x64, or the Microsoft.Windows.SDK.BuildTools
                   NuGet package). Defaults to the PATH.
 The combined launcher (Docklume.exe) is for the portable download only and is
 not part of the package: the package has its own Start menu entry.
#>
param(
 [Parameter(Mandatory=$true)][string]$BinaryDirectory,
 [string]$OutputDirectory,
 [string]$ToolsDirectory
)
$ErrorActionPreference='Stop'
# Same release checks as the installer and portable build (release-env.ps1).
. (Join-Path $PSScriptRoot 'release-env.ps1')
$root=Split-Path -Parent $PSScriptRoot
if(!$OutputDirectory){$OutputDirectory=Join-Path $root 'target'}
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
function Tool([string]$name){ if($ToolsDirectory){Join-Path $ToolsDirectory $name}else{$name} }
$stage=Join-Path $root 'target/msix-stage'
Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $stage 'Assets') | Out-Null
foreach($exe in @('docklume.exe','docklume-settings.exe','docklume-island.exe')) {
 Copy-Item -LiteralPath (Join-Path $BinaryDirectory $exe) -Destination $stage -Force
}
Copy-Item -LiteralPath (Join-Path $BinaryDirectory 'WebView2Loader.dll') -Destination $stage -Force
Test-ReleasePayload @(Get-ChildItem -LiteralPath $stage -File | Where-Object Extension -in '.exe','.dll' | ForEach-Object FullName)
# Settings opens these two from the folder it runs from, as `.txt` files.
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE.txt') -Force
Copy-Item -LiteralPath (Join-Path $root 'THIRD-PARTY-NOTICES.txt') -Destination $stage -Force
# Package logos at every scale and target size (Assets), indexed in resources.pri.
$assets=Join-Path $root 'packaging/msix/Assets'
Copy-Item -Path (Join-Path $assets '*.png') -Destination (Join-Path $stage 'Assets') -Force
Copy-Item -LiteralPath (Join-Path $root 'packaging/msix/AppxManifest.xml') -Destination $stage -Force
$priRoot=Join-Path $root 'target/msix-pri'
Remove-Item -LiteralPath $priRoot -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $priRoot | Out-Null
Copy-Item -LiteralPath (Join-Path $stage 'Assets') -Destination $priRoot -Recurse
$config=Join-Path $root 'target/msix-priconfig.xml'
& (Tool 'makepri.exe') createconfig /cf $config /dq en-US /pv 10.0.0 /o
if($LASTEXITCODE){throw 'makepri createconfig failed'}
# One resources.pri: the default config also splits resources by language and
# scale into extra .pri files, which only app bundles use.
$text=[IO.File]::ReadAllText($config)
[IO.File]::WriteAllText($config,[regex]::Replace($text,'(?s)<packaging>.*?</packaging>',''))
& (Tool 'makepri.exe') new /pr $priRoot /cf $config /mn (Join-Path $stage 'AppxManifest.xml') /of (Join-Path $stage 'resources.pri') /o
if($LASTEXITCODE){throw 'makepri new failed'}
$version=([xml](Get-Content -Raw (Join-Path $root 'packaging/msix/AppxManifest.xml'))).Package.Identity.Version
$msix=Join-Path $OutputDirectory "DockLume_${version}_x64.msix"
& (Tool 'makeappx.exe') pack /d $stage /p $msix /o
if($LASTEXITCODE){throw 'MSIX packaging failed'}
# .msixupload: a zip holding the package, accepted by Partner Center like the .msix.
$upload=Join-Path $OutputDirectory "DockLume_${version}_x64.msixupload"
Remove-Item -LiteralPath $upload -ErrorAction SilentlyContinue
$zip=Join-Path $OutputDirectory "DockLume_${version}_x64.msixupload.zip"
Remove-Item -LiteralPath $zip -ErrorAction SilentlyContinue
Compress-Archive -LiteralPath $msix -DestinationPath $zip -CompressionLevel Optimal
Move-Item -LiteralPath $zip -Destination $upload
Get-FileHash -Algorithm SHA256 $msix,$upload | Format-Table Hash,Path -AutoSize
Write-Host 'Unsigned packages created. The Store signs them; to test locally use scripts/test-msix.ps1.'
