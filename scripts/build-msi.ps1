<#
 Builds the Windows Installer package of Docklume: Docklume_<version>_x64.msi
 (packaging/msi/Docklume.wxs), per-machine, into Program Files\Docklume.

 -BinaryDirectory  folder with docklume.exe, docklume-settings.exe,
                   docklume-island.exe and WebView2Loader.dll (the
                   Docklume-portable folder made by build-release.ps1).
 -OutputDirectory  where the .msi goes (default: target).
 -Wix              path to wix.exe, WiX Toolset v4 or later
                   (dotnet tool install --global wix). Defaults to the PATH.
                   WiX v6+ asks you to accept its OSMF EULA first
                   (see https://wixtoolset.org/osmf/).

 Example:
   scripts/build-release.ps1
   scripts/build-msi.ps1 -BinaryDirectory dist-release/Docklume-portable
#>
param(
 [Parameter(Mandatory=$true)][string]$BinaryDirectory,
 [string]$OutputDirectory,
 [string]$Wix = 'wix'
)
$ErrorActionPreference='Stop'
# Same release checks as the installer, portable and MSIX builds.
. (Join-Path $PSScriptRoot 'release-env.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$bin=[IO.Path]::GetFullPath($BinaryDirectory)
if(!$OutputDirectory){$OutputDirectory=Join-Path $root 'target'}
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$OutputDirectory=[IO.Path]::GetFullPath($OutputDirectory)

$payload=@('docklume.exe','docklume-settings.exe','docklume-island.exe','WebView2Loader.dll') | ForEach-Object {
 $f=Join-Path $bin $_
 if(!(Test-Path -LiteralPath $f)){throw "$_ missing in $bin"}
 $f
}
Test-ReleasePayload $payload

# Product version: the workspace version in Cargo.toml (major.minor.patch).
$version=(Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if(!$version){throw 'Could not read the version from Cargo.toml'}

$msi=Join-Path $OutputDirectory "Docklume_${version}_x64.msi"
& $Wix build -arch x64 -pdbtype none `
 -d "Version=$version" -d "BinDir=$bin" -d "RootDir=$root" `
 -o $msi (Join-Path $root 'packaging/msi/Docklume.wxs')
if($LASTEXITCODE){throw 'wix build failed'}
Get-FileHash -Algorithm SHA256 $msi | Format-Table Hash,Path -AutoSize
