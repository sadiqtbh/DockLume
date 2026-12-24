# Builds only the website installer (Docklume_<version>_x64-setup.exe) from the
# release binaries already in target\release (made by release-all).
# Output: dist-release\Docklume-<version>\. Log: target\installer.log, status: target\installer.status
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = Join-Path $root 'target'
$status = Join-Path $target 'installer.status'
$log = Join-Path $target 'installer.log'
Set-Content -LiteralPath $status -Value 'RUNNING'
Set-Content -LiteralPath $log -Value "Started $(Get-Date -Format s)"
function Log([string]$t) { Add-Content -LiteralPath $log -Value $t; Write-Host $t }
$ok = $false
try {
    . (Join-Path $PSScriptRoot 'release-env.ps1')
    $version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $dist = Join-Path $root "dist-release\Docklume-$version"
    New-Item -ItemType Directory -Force $dist | Out-Null
    foreach ($n in 'docklume.exe', 'docklume-island.exe') {
        if (!(Test-Path (Join-Path $target "release\$n"))) { throw "target\release\$n is missing; run release-all first." }
    }
    $triple = ((rustc -vV | Select-String '^host: ').Line -replace '^host: ', '').Trim()
    Log "Version $version, target $triple"
    $binaries = Join-Path $root 'apps\settings\src-tauri\binaries'
    New-Item -ItemType Directory -Force $binaries | Out-Null
    Copy-Item (Join-Path $target 'release\docklume.exe') (Join-Path $binaries "docklume-$triple.exe") -Force
    $resources = [ordered]@{}
    $resources[((Join-Path $target 'release\docklume-island.exe') -replace '\\', '/')] = 'docklume-island.exe'
    $resources[((Join-Path $root 'LICENSE') -replace '\\', '/')] = 'LICENSE.txt'
    $resources[((Join-Path $root 'THIRD-PARTY-NOTICES.txt') -replace '\\', '/')] = 'THIRD-PARTY-NOTICES.txt'
    $extra = Join-Path $env:TEMP 'docklume-installer.conf.json'
    @{ bundle = @{ resources = $resources; createUpdaterArtifacts = $false }; build = @{ beforeBuildCommand = '' } } |
        ConvertTo-Json -Depth 5 | Set-Content -Encoding ascii $extra
    Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter '*-setup.exe' -ErrorAction SilentlyContinue | Remove-Item -Force
    Push-Location (Join-Path $root 'apps\settings')
    try {
        if (!(Test-Path 'dist\index.html')) {
            Log 'Building the Settings front end'
            $ErrorActionPreference = 'Continue'
            & npm.cmd run build *>&1 | ForEach-Object { Log "$_" }
            $ErrorActionPreference = 'Stop'
            if ($LASTEXITCODE) { throw 'Front-end build failed' }
        }
        $tauri = Join-Path (Get-Location) 'node_modules\.bin\tauri.cmd'
        if (!(Test-Path $tauri)) { throw "Tauri CLI not found at $tauri" }
        Log "Running tauri build (this compiles Settings; it can take 10+ minutes)"
        # Tauri prints progress on stderr; with 'Stop' PowerShell would abort on the first line.
        $ErrorActionPreference = 'Continue'
        & $tauri build --config src-tauri/tauri.bundle.conf.json --config $extra *>&1 | ForEach-Object { Log "$_" }
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code) { throw "tauri build failed ($code)" }
    } finally { Pop-Location }
    $setup = Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter "*_${version}_x64-setup.exe" | Select-Object -First 1
    if (!$setup) { throw 'The installer was not created' }
    Test-ReleasePayload @((Join-Path $target 'release\docklume-settings.exe'))
    $out = Join-Path $dist "Docklume_${version}_x64-setup.exe"
    Copy-Item -LiteralPath $setup.FullName -Destination $out -Force
    Log ("Installer: $out  ({0:N2} MB)  SHA256 {1}" -f ((Get-Item $out).Length / 1MB), (Get-FileHash $out).Hash)
    $ok = $true
} catch {
    Log "FAILED: $_"
} finally {
    Set-Content -LiteralPath $status -Value ($(if ($ok) { 'OK' } else { 'FAILED' }) + ' ' + (Get-Date -Format s))
}
