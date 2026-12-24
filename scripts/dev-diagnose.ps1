# Writes what decides whether notifications pop up to target\dev-diagnose.txt.
$out = Join-Path $PSScriptRoot '..\target\dev-diagnose.txt'
$lines = @()
try {
    Add-Type -Namespace Native -Name Shell -MemberDefinition '[DllImport("shell32.dll")] public static extern int SHQueryUserNotificationState(out int state);'
    $state = 0; [void][Native.Shell]::SHQueryUserNotificationState([ref]$state)
    $lines += "QUNS state: $state  (1 not present, 2 busy, 3 D3D full screen, 4 presentation, 5 accepts notifications, 6 quiet time, 7 app)"
} catch { $lines += "QUNS error: $_" }
$base = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings'
$lines += "Global toasts: " + ((Get-ItemProperty $base -ErrorAction SilentlyContinue | Select-Object NOC_GLOBAL_SETTING_TOASTS_ENABLED, NOC_GLOBAL_SETTING_ALLOW_TOASTS_ABOVE_LOCK | Out-String).Trim())
$ps = Join-Path $base '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$lines += "PowerShell app: " + ((Get-ItemProperty $ps -ErrorAction SilentlyContinue | Select-Object Enabled, ShowBanner, ShowInActionCenter | Out-String).Trim())
$lines += "Focus/DND (QuietHours): " + ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings' -ErrorAction SilentlyContinue).NOC_GLOBAL_SETTING_SUPRESS_TOASTS_WHILE_DUPLICATING)
Get-CimInstance Win32_Process -Filter "Name like 'docklume%'" | ForEach-Object {
    $lines += "process $($_.Name) pid=$($_.ProcessId) parent=$($_.ParentProcessId) path=$($_.ExecutablePath)"
}
$cfg = Join-Path $env:APPDATA 'Docklume\config.json'
if (Test-Path $cfg) {
    $c = Get-Content $cfg -Raw | ConvertFrom-Json
    $lines += "config: islandEnabled=$($c.islandEnabled) islandNotifications=$($c.islandNotifications) notificationFocus=$($c.notificationFocus) hideWindowsBanners=$($c.hideWindowsBanners) trayNotifications=$($c.systemTray.notifications)"
}
$ini = Join-Path $env:APPDATA 'Docklume\island.ini'
if (Test-Path $ini) { $lines += "island.ini:"; $lines += (Get-Content $ini | Select-String 'Notif|DnD') }
$lines | Set-Content -LiteralPath $out
