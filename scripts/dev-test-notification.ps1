# Sends ordinary Windows notifications (from Windows PowerShell), to try how
# Docklume shows them: on the Dynamic Island, in the bell list, and whether
# Windows' own pop-up also appears. Times go to target\dev-toast.log.
param([int]$Count = 1, [int]$Delay = 0)
$log = Join-Path $PSScriptRoot '..\target\dev-toast.log'
try {
    if ($Delay -gt 0) { Start-Sleep -Seconds $Delay }
    $null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
    $null = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]
    $aumid = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
    for ($i = 1; $i -le $Count; $i++) {
        $time = Get-Date -Format 'HH:mm:ss.fff'
        $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
        $xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>Docklume test $i</text><text>Sent at $time</text></binding></visual></toast>")
        $toast = New-Object Windows.UI.Notifications.ToastNotification $xml
        [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($aumid).Show($toast)
        Add-Content -LiteralPath $log -Value "sent $i at $time"
        Write-Host "sent $i at $time"
        if ($i -lt $Count) { Start-Sleep -Seconds 4 }
    }
} catch {
    Add-Content -LiteralPath $log -Value "error: $_"
    Write-Host "error: $_"
}
Start-Sleep -Seconds 2
