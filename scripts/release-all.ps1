# Builds the final release of Docklume in one go and collects everything in
# dist-release\Docklume-<version>\:
#   Docklume_<version>_x64-setup.exe      installer (website download)
#   Docklume-<version>-portable.exe       one-file portable version
#   DockLume_<version>.0_x64.msixupload   Microsoft Store upload (unsigned; the Store signs it)
#   DockLume_<version>.0_x64.msix         the same package, unwrapped
#   SHA256SUMS.txt
# Everything is shown in the window and saved to target\release-all.log;
# target\release-all.status ends as OK or FAILED.
#
#   release-all.cmd              build everything
#   release-all.cmd -Install     also install the new setup over this PC's Docklume
param([switch]$Install, [switch]$NoPause)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = Join-Path $root 'target'
New-Item -ItemType Directory -Force $target | Out-Null
$status = Join-Path $target 'release-all.status'
Set-Content -LiteralPath $status -Value 'RUNNING'
# A log per run, so an older window that is still open cannot lock it.
$log = Join-Path $target ('release-all-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.log')
Start-Transcript -LiteralPath $log -Force -ErrorAction SilentlyContinue | Out-Null
Set-Content -LiteralPath (Join-Path $target 'release-all.logpath') -Value $log
function Step([string]$text) { Write-Host ''; Write-Host "==> $text" -ForegroundColor Cyan }

$ok = $false
try {
    # The island compiler, before release-env so its path is mapped out too.
    if (-not $env:DOCKLUME_CPP_COMPILER -or -not (Test-Path -LiteralPath $env:DOCKLUME_CPP_COMPILER)) {
        $env:DOCKLUME_CPP_COMPILER = @(
            (Join-Path $env:USERPROFILE 'Documents\Codex\2026-11-16\store-title-docklume-lightweight-dock-for\work\island-toolchain\bin\clang++.exe')
        ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    }
    if (-not $env:DOCKLUME_CPP_COMPILER) { throw 'clang++ for the island was not found. Set DOCKLUME_CPP_COMPILER.' }
    . (Join-Path $PSScriptRoot 'release-env.ps1')

    $version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $msixVersion = ([xml](Get-Content -Raw (Join-Path $root 'packaging/msix/AppxManifest.xml'))).Package.Identity.Version
    if ($msixVersion -ne "$version.0") { throw "Version mismatch: Cargo.toml $version, AppxManifest $msixVersion" }
    $dist = Join-Path $root "dist-release\Docklume-$version"
    $payload = Join-Path $root 'dist-release\Docklume-portable'
    Remove-Item -LiteralPath $dist, $payload -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $dist, $payload | Out-Null
    Step "Docklume $version (Store $msixVersion) from $root"
    & cargo --version; & rustc --version

    Step 'Settings window (front end)'
    Push-Location (Join-Path $root 'apps\settings')
    try {
        if (!(Test-Path 'node_modules')) { & npm.cmd install; if ($LASTEXITCODE) { throw 'npm install failed' } }
        & npm.cmd run build; if ($LASTEXITCODE) { throw 'Front-end build failed' }
        Get-ChildItem dist -Recurse -Filter *.map | Remove-Item -Force
    } finally { Pop-Location }

    Push-Location $root
    try {
        Step 'Tests'
        & cargo test -q -p docklume-config -p docklume-core -p docklume-imaging -p docklume-shell -p docklume -p docklume-settings
        if ($LASTEXITCODE) { throw 'Tests failed' }
        Step 'Dock and Settings (Rust, release)'
        & cargo build --release -p docklume -p docklume-settings
        if ($LASTEXITCODE) { throw 'Rust build failed' }
    } finally { Pop-Location }

    Step 'Dynamic Island (C++)'
    & (Join-Path $PSScriptRoot 'build-island.ps1') -Compiler $env:DOCKLUME_CPP_COMPILER -PrefixMaps $script:CppPrefixMaps

    Step 'Portable version'
    foreach ($name in @('docklume.exe', 'docklume-settings.exe', 'docklume-island.exe')) {
        Copy-Item -LiteralPath (Join-Path $target "release\$name") -Destination $payload -Force
    }
    $loader = Get-ChildItem -LiteralPath (Join-Path $target 'release') -Filter WebView2Loader.dll -Recurse |
        Where-Object { $_.FullName -match 'x64|target\\release\\WebView2Loader' } | Select-Object -First 1
    if (!$loader) { throw 'WebView2Loader.dll missing in target\release.' }
    Copy-Item -LiteralPath $loader.FullName -Destination $payload -Force
    foreach ($name in @('LICENSE', 'THIRD-PARTY-NOTICES.txt')) { Copy-Item -LiteralPath (Join-Path $root $name) -Destination $payload -Force }
    $portable = Join-Path $dist "Docklume-$version-portable.exe"
    $csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    $cscArgs = @('/nologo', '/target:winexe', '/optimize+', '/debug-', "/out:$portable", "/win32icon:$(Join-Path $root 'assets\brand\docklume.ico')", '/reference:System.Windows.Forms.dll', (Join-Path $root 'launcher\CombinedLauncher.cs'))
    foreach ($name in @('docklume.exe', 'docklume-settings.exe', 'docklume-island.exe', 'WebView2Loader.dll', 'LICENSE', 'THIRD-PARTY-NOTICES.txt')) { $cscArgs += "/resource:$(Join-Path $payload $name),$name" }
    & $csc @cscArgs
    if ($LASTEXITCODE) { throw 'Portable launcher build failed' }
    Test-ReleasePayload (@(Get-ChildItem -LiteralPath $payload -File | ForEach-Object FullName) + $portable)

    Step 'Installer'
    $triple = ((rustc -vV | Select-String '^host: ').Line -replace '^host: ', '').Trim()
    $binaries = Join-Path $root 'apps\settings\src-tauri\binaries'
    New-Item -ItemType Directory -Force $binaries | Out-Null
    Copy-Item (Join-Path $target 'release\docklume.exe') (Join-Path $binaries "docklume-$triple.exe") -Force
    $resources = [ordered]@{}
    $resources[((Join-Path $target 'release\docklume-island.exe') -replace '\\', '/')] = 'docklume-island.exe'
    $resources[((Join-Path $root 'LICENSE') -replace '\\', '/')] = 'LICENSE.txt'
    $resources[((Join-Path $root 'THIRD-PARTY-NOTICES.txt') -replace '\\', '/')] = 'THIRD-PARTY-NOTICES.txt'
    $bundle = @{ resources = $resources }
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY) { $bundle.createUpdaterArtifacts = $false }
    # The front end is already built above.
    $extra = Join-Path $env:TEMP 'docklume-installer.conf.json'
    @{ bundle = $bundle; build = @{ beforeBuildCommand = '' } } | ConvertTo-Json -Depth 5 | Set-Content -Encoding ascii $extra
    Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter '*-setup.exe' -ErrorAction SilentlyContinue | Remove-Item -Force
    Push-Location (Join-Path $root 'apps\settings')
    try {
        $tauriArgs = @('build', '--config', 'src-tauri/tauri.bundle.conf.json', '--config', $extra)
        $ErrorActionPreference = 'Continue'
        if (Get-Command pnpm -ErrorAction SilentlyContinue) { & pnpm tauri @tauriArgs } else { & npm.cmd exec -- tauri @tauriArgs }
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code) { throw 'Installer build (tauri build) failed' }
    } finally { Pop-Location }
    Test-ReleasePayload @((Join-Path $target 'release\docklume-settings.exe'), (Join-Path $binaries "docklume-$triple.exe"))
    $setup = Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter "*_${version}_x64-setup.exe" | Select-Object -First 1
    if (!$setup) { throw 'The installer was not created' }
    $setupOut = Join-Path $dist "Docklume_${version}_x64-setup.exe"
    Copy-Item -LiteralPath $setup.FullName -Destination $setupOut -Force

    Step 'Microsoft Store package'
    $makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe", "$env:USERPROFILE\.nuget\packages\microsoft.windows.sdk.buildtools\*\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.DirectoryName 'makepri.exe') } | Sort-Object FullName -Descending | Select-Object -First 1
    if (!$makeappx) {
        # The SDK tools unpacked next to the build folders for earlier Store builds.
        $makeappx = Get-ChildItem (Join-Path $env:USERPROFILE 'Documents\Docklume-build\msix-tools') -Recurse -Filter makeappx.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' -and (Test-Path (Join-Path $_.DirectoryName 'makepri.exe')) } | Sort-Object FullName -Descending | Select-Object -First 1
    }
    if (!$makeappx) { throw 'makeappx.exe / makepri.exe not found (Windows SDK). Install the Windows SDK, then run this again.' }
    Write-Host "Windows SDK tools: $($makeappx.DirectoryName)"
    & (Join-Path $PSScriptRoot 'build-msix.ps1') -BinaryDirectory $payload -OutputDirectory $dist -ToolsDirectory $makeappx.DirectoryName

    Step 'Checksums'
    Get-ChildItem -LiteralPath $dist -File | Where-Object Name -ne 'SHA256SUMS.txt' | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLower(), $_.Name
    } | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')
    Get-ChildItem -LiteralPath $dist -File | Format-Table Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } } -AutoSize

    if ($Install) {
        Step 'Installing the new version on this PC'
        # WaitForExit, not -Wait: -Wait also waits for the dock the installer starts.
        $p = Start-Process -FilePath $setupOut -ArgumentList '/S' -PassThru
        $p.WaitForExit()
        if ($p.ExitCode) { throw "Setup exited with code $($p.ExitCode)" }
        Start-Sleep -Seconds 2
        $installed = Join-Path $env:LOCALAPPDATA 'Programs\Docklume\docklume.exe'
        if (-not (Get-Process docklume -ErrorAction SilentlyContinue)) { Start-Process -FilePath $installed }
        Get-Item (Join-Path $env:LOCALAPPDATA 'Programs\Docklume\docklume*.exe') | Format-Table Name, Length, LastWriteTime -AutoSize
    }
    Write-Host "Release files: $dist"
    $ok = $true
}
catch {
    Write-Host ''
    Write-Host "FAILED: $_" -ForegroundColor Red
}
finally {
    Set-Content -LiteralPath $status -Value ($(if ($ok) { 'OK' } else { 'FAILED' }) + ' ' + (Get-Date -Format s))
    Stop-Transcript -ErrorAction SilentlyContinue | Out-Null
    Write-Host ''
    if ($ok) { Write-Host 'Done.' -ForegroundColor Green }
    else { Write-Host 'The build stopped. The details are above and in target\release-all-*.log.' -ForegroundColor Yellow }
    if (-not $NoPause) { Read-Host 'Press Enter to close this window' | Out-Null }
}
