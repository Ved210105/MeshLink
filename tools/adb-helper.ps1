# One-time ADB setup that lets MeshLink sync every copy silently in the background (Mode D).
# Usage: .\tools\adb-helper.ps1 [-Serial <adb-serial>] [-WithNotifications]
# Grants survive reboots but not an uninstall. After a reboot or app update, open MeshLink
# once and tap "Allow" if Android asks to let it access all device logs.
param([string]$Serial = "", [switch]$WithNotifications)
$ErrorActionPreference = "Stop"
$Pkg = "dev.meshlink"
$AdbArgs = if ($Serial) { @("-s", $Serial) } else { @() }

$installed = & adb @AdbArgs shell pm list packages --user 0 $Pkg
if (-not ($installed -match "package:$Pkg$")) {
    Write-Error "MeshLink ($Pkg) is not installed on this device. Install the APK first."
}

Write-Host "1/5 Granting READ_LOGS (detects copies in other apps)..."
& adb @AdbArgs shell pm grant $Pkg android.permission.READ_LOGS
Write-Host "2/5 Allowing 'Display over other apps' (reads the clipboard invisibly)..."
& adb @AdbArgs shell appops set $Pkg SYSTEM_ALERT_WINDOW allow
Write-Host "3/5 Exempting MeshLink from battery optimisation / background limits..."
& adb @AdbArgs shell cmd deviceidle whitelist "+$Pkg" | Out-Null
& adb @AdbArgs shell cmd appops set $Pkg RUN_ANY_IN_BACKGROUND allow
& adb @AdbArgs shell cmd appops set $Pkg RUN_IN_BACKGROUND allow
if ($WithNotifications) {
    Write-Host "4/5 Granting notification access..."
    & adb @AdbArgs shell cmd notification allow_listener "$Pkg/$Pkg.notif.MeshNotificationListener"
} else {
    Write-Host "4/5 Skipping notification access (pass -WithNotifications, or enable it in MeshLink > Setup)."
}
Write-Host "5/5 Restarting MeshLink..."
& adb @AdbArgs shell am force-stop $Pkg
& adb @AdbArgs shell am start -n "$Pkg/.ui.MainActivity" | Out-Null

Write-Host ""
Write-Host "Done. On the device: if Android asks 'Allow MeshLink to access all device logs?', tap Allow."
Write-Host "MeshLink > Setup shows 'Silent background clipboard: Active' once it is working."
