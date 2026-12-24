# Builds the one-step installer: Docklume_<version>_x64-setup.exe.
# Usage: scripts/build-release.ps1 first (it builds the island renderer and
# copies WebView2Loader.dll into target/release), then
#        scripts/build-installer.ps1   (from any folder)
#
# Uses the stable x86_64-pc-windows-gnu toolchain, like build-release.ps1;
# no Visual Studio is needed. Tauri downloads NSIS on first use.
#
# With TAURI_SIGNING_PRIVATE_KEY (and TAURI_SIGNING_PRIVATE_KEY_PASSWORD) set,
# it also writes the updater signature (<installer>.sig). Without them it
# builds an unsigned installer, fine for local testing.

# Not 'Stop': Windows PowerShell turns cargo's progress on stderr into errors;
# each native step checks $LASTEXITCODE instead.
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
# Overrides rust-toolchain.toml, which would otherwise pick the host default
# (MSVC) toolchain for the cargo calls Tauri makes.
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
# Stripped binaries without build paths, as in build-release.ps1.
. (Join-Path $PSScriptRoot 'release-env.ps1')
Push-Location $root
try {
    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $triple = ((rustc -vV | Select-String '^host: ').Line -replace '^host: ', '').Trim()
    if (-not $triple) { throw 'Could not read the Rust host triple' }

    cargo build --release -p docklume
    if ($LASTEXITCODE) { throw 'cargo build docklume failed' }

    # Tauri bundles sidecars from src-tauri/binaries/<name>-<target triple>.exe.
    $binaries = Join-Path $root 'apps/settings/src-tauri/binaries'
    New-Item -ItemType Directory -Force $binaries -ErrorAction Stop | Out-Null
    Copy-Item (Join-Path $target 'release/docklume.exe') (Join-Path $binaries "docklume-$triple.exe") -Force -ErrorAction Stop

    # The island renderer sits next to docklume.exe, which starts it.
    $island = Join-Path $target 'release/docklume-island.exe'
    if (-not (Test-Path -LiteralPath $island)) { throw 'docklume-island.exe missing: run scripts/build-release.ps1 first.' }
    $resources = [ordered]@{ ($island -replace '\\', '/') = 'docklume-island.exe' }
    # The license and notices the About section opens.
    $resources[((Join-Path $root 'LICENSE') -replace '\\', '/')] = 'LICENSE.txt'
    $resources[((Join-Path $root 'THIRD-PARTY-NOTICES.txt') -replace '\\', '/')] = 'THIRD-PARTY-NOTICES.txt'
    $extra = Join-Path $env:TEMP 'docklume-installer.conf.json'
    $bundle = @{ resources = $resources }
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
        Write-Warning 'TAURI_SIGNING_PRIVATE_KEY is not set: building without the updater signature.'
        $bundle.createUpdaterArtifacts = $false
    }
    @{ bundle = $bundle } | ConvertTo-Json -Depth 5 | Set-Content -Encoding ascii $extra
    $configs = @('--config', 'src-tauri/tauri.bundle.conf.json', '--config', $extra)

    Push-Location (Join-Path $root 'apps/settings')
    try {
        pnpm tauri build @configs
        if ($LASTEXITCODE) { throw 'tauri build failed' }
    } finally { Pop-Location }

    # The installed files: the Settings app, the dock and the island.
    Test-ReleasePayload @((Join-Path $target 'release/docklume-settings.exe'), (Join-Path $binaries "docklume-$triple.exe"), $island)
    Get-ChildItem (Join-Path $target 'release/bundle/nsis/*-setup.exe*') |
        Select-Object FullName, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } }
} finally { Pop-Location }
