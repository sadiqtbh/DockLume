# Builds only the Microsoft Store package (.msix and .msixupload) from the
# binaries in dist-release\Docklume-portable, made by release-all.
# Writes target\store-package.status (OK or FAILED) and target\store-package.log.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = Join-Path $root 'target'
$status = Join-Path $target 'store-package.status'
Set-Content -LiteralPath $status -Value 'RUNNING'
$ok = $false
try {
    $version = ([xml](Get-Content -Raw (Join-Path $root 'packaging/msix/AppxManifest.xml'))).Package.Identity.Version
    $dist = Join-Path $root "dist-release\Docklume-$($version.Substring(0, $version.LastIndexOf('.')))"
    New-Item -ItemType Directory -Force $dist | Out-Null
    $makeappx = Get-ChildItem (Join-Path $env:USERPROFILE 'Documents\Docklume-build\msix-tools') -Recurse -Filter makeappx.exe -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\' -and (Test-Path (Join-Path $_.DirectoryName 'makepri.exe')) } | Sort-Object FullName -Descending | Select-Object -First 1
    if (!$makeappx) { throw 'makeappx.exe not found' }
    & (Join-Path $PSScriptRoot 'build-msix.ps1') -BinaryDirectory (Join-Path $root 'dist-release\Docklume-portable') -OutputDirectory $dist -ToolsDirectory $makeappx.DirectoryName *>&1 |
        Out-File -FilePath (Join-Path $target 'store-package.log') -Encoding utf8
    Get-ChildItem -LiteralPath $dist -Filter 'DockLume_*' | Format-Table Name, Length -AutoSize | Out-String | Add-Content (Join-Path $target 'store-package.log')
    $ok = $true
} catch {
    "FAILED: $_" | Add-Content (Join-Path $target 'store-package.log')
} finally {
    Set-Content -LiteralPath $status -Value ($(if ($ok) { 'OK' } else { 'FAILED' }) + ' ' + (Get-Date -Format s))
}
