# Builds Docklume from this folder and installs the new build over the
# installed one (keeping a backup), so changes can be tried right away. Everything it does is
# shown in the window and saved to target\dev-build.log.
#
#   dev-build-and-run.cmd            build everything and run it
#   dev-build-and-run.cmd -SkipIsland   skip the C++ island (faster)
#   dev-restore-installed.cmd        put the installed Docklume files from before back
param([switch]$SkipIsland, [switch]$Restore, [switch]$NoPause)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = Join-Path $root 'target'
New-Item -ItemType Directory -Force $target | Out-Null
$log = Join-Path $target 'dev-build.log'
$status = Join-Path $target 'dev-build.status'
Set-Content -LiteralPath $status -Value 'RUNNING'
Start-Transcript -LiteralPath $log -Force | Out-Null
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Docklume'
$installed = Join-Path $installDir 'docklume.exe'
# The installed files from before the first test build, put back by -Restore.
$backup = Join-Path $installDir '_backup-before-dev-build'
$built = Join-Path $target 'release\docklume.exe'

function Step([string]$text) { Write-Host ''; Write-Host "==> $text" -ForegroundColor Cyan }

# Quits every running Docklume (dock, side dock, island, watchdog) and gives the
# Windows taskbar back, the way the installer does.
function Stop-Docklume {
    foreach ($exe in @($built, $installed)) {
        if (Test-Path -LiteralPath $exe) { & $exe --restore 2>$null; break }
    }
    for ($i = 0; $i -lt 50 -and (Get-Process docklume -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 100 }
    Get-Process docklume, docklume-island, docklume-settings -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
    foreach ($exe in @($built, $installed)) {
        if (Test-Path -LiteralPath $exe) { & $exe --restore 2>$null; break }
    }
}

$ok = $false
try {
    if ($Restore) {
        Step 'Putting your previous Docklume back'
        if (-not (Test-Path -LiteralPath $backup)) { throw "No backup found in $backup" }
        Stop-Docklume
        Copy-Item -Path (Join-Path $backup '*') -Destination $installDir -Force
        Start-Process -FilePath $installed -WorkingDirectory $installDir
        $ok = $true
        return
    }

    $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
    Step "Docklume source: $root"
    & cargo --version; & rustc --version

    Step 'Settings window (front end)'
    Push-Location (Join-Path $root 'apps\settings')
    try {
        if (!(Test-Path 'node_modules')) { & npm.cmd ci; if ($LASTEXITCODE) { throw 'npm ci failed' } }
        & npm.cmd run build; if ($LASTEXITCODE) { throw 'Front-end build failed' }
    } finally { Pop-Location }

    Step 'Tests'
    Push-Location $root
    try {
        & cargo test -q -p docklume-config -p docklume-core -p docklume-imaging -p docklume-shell
        if ($LASTEXITCODE) { throw 'Tests failed' }

        Step 'Dock and Settings (Rust, release)'
        & cargo build --release -p docklume -p docklume-settings
        if ($LASTEXITCODE) { throw 'Rust build failed' }
    } finally { Pop-Location }

    if (-not $SkipIsland) {
        Step 'Dynamic Island (C++)'
        $compiler = $env:DOCKLUME_CPP_COMPILER
        if (-not $compiler -or -not (Test-Path -LiteralPath $compiler)) {
            $candidates = @(
                (Join-Path $env:USERPROFILE 'Documents\Codex\2026-11-16\store-title-docklume-lightweight-dock-for\work\island-toolchain\bin\clang++.exe')
            )
            $compiler = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        }
        if (-not $compiler) { throw 'clang++ for the island was not found. Set DOCKLUME_CPP_COMPILER or run with -SkipIsland.' }
        Write-Host "Compiler: $compiler"
        & (Join-Path $PSScriptRoot 'build-island.ps1') -Compiler $compiler
    }

    foreach ($name in @('docklume.exe', 'docklume-settings.exe')) {
        if (-not (Test-Path -LiteralPath (Join-Path $target "release\$name"))) { throw "$name was not built" }
    }
    Step 'Installing the new build over your Docklume (the old files are backed up)'
    if (-not (Test-Path -LiteralPath $installDir)) { throw "Docklume is not installed in $installDir" }
    $files = @('docklume.exe', 'docklume-settings.exe', 'docklume-island.exe')
    if (-not (Test-Path -LiteralPath $backup)) {
        New-Item -ItemType Directory -Force $backup | Out-Null
        foreach ($name in $files + 'WebView2Loader.dll') {
            $file = Join-Path $installDir $name
            if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination $backup }
        }
        Write-Host "Backup of the installed files: $backup"
    }
    Stop-Docklume
    foreach ($name in $files) {
        $file = Join-Path $target "release\$name"
        if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination $installDir -Force; Write-Host "updated $name" }
    }
    Start-Process -FilePath $installed -WorkingDirectory $installDir
    Get-Item (Join-Path $installDir 'docklume*.exe') | Format-Table Name, Length, LastWriteTime -AutoSize
    $ok = $true
}
catch {
    Write-Host ''
    Write-Host "FAILED: $_" -ForegroundColor Red
}
finally {
    Set-Content -LiteralPath $status -Value ($(if ($ok) { 'OK' } else { 'FAILED' }) + ' ' + (Get-Date -Format s))
    Stop-Transcript | Out-Null
    Write-Host ''
    if ($ok) { Write-Host 'Done. The new Docklume is running.' -ForegroundColor Green }
    else { Write-Host 'The build stopped. The details are above and in target\dev-build.log.' -ForegroundColor Yellow }
    if (-not $NoPause) { Read-Host 'Press Enter to close this window' | Out-Null }
}
