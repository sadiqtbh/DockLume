# Writes target\install-check.txt: the installed Docklume files next to the
# ones in the newest dist-release build, so you can see they match.
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$out = Join-Path $root 'target\install-check.txt'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Docklume'
$built = Join-Path $root 'dist-release\Docklume-portable'
$lines = @("Checked $(Get-Date -Format s)", "Installed in $dir")
foreach ($name in 'docklume.exe', 'docklume-settings.exe', 'docklume-island.exe') {
    $a = Join-Path $dir $name; $b = Join-Path $built $name
    $ha = if (Test-Path $a) { (Get-FileHash $a).Hash } else { 'missing' }
    $hb = if (Test-Path $b) { (Get-FileHash $b).Hash } else { 'missing' }
    $ver = if (Test-Path $a) { (Get-Item $a).VersionInfo.ProductVersion } else { '' }
    $lines += '{0,-24} version {1,-10} {2}' -f $name, $ver, $(if ($ha -eq $hb) { 'MATCHES new build' } else { "DIFFERENT (installed $ha, build $hb)" })
}
$reg = Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall | Get-ItemProperty | Where-Object DisplayName -eq 'Docklume'
$lines += "Apps list: $($reg.DisplayName) $($reg.DisplayVersion)"
$lines += "Running: " + ((Get-Process docklume, docklume-island -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')
$lines | Set-Content -Encoding utf8 $out
