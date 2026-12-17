#!/usr/bin/env bash
# One-time ADB setup that lets MeshLink sync every copy silently in the background (Mode D).
#
# Usage: ./tools/adb-helper.sh [adb-serial] [--with-notifications]
#   adb-serial            pick a device when several are connected (see `adb devices`)
#   --with-notifications  also grant notification access (call/message mirroring + replies)
#
# Grants survive reboots but not an uninstall. After a reboot or app update, open MeshLink
# once and tap "Allow" if Android asks to let it access all device logs.
set -euo pipefail

PKG="dev.meshlink"
ADB_ARGS=()
WITH_NOTIF=0
for arg in "$@"; do
    case "$arg" in
        --with-notifications) WITH_NOTIF=1 ;;
        *) ADB_ARGS=(-s "$arg") ;;
    esac
done
adb_() { adb "${ADB_ARGS[@]}" "$@"; }

if ! adb_ shell pm list packages --user 0 "$PKG" 2>/dev/null | grep -q "package:$PKG\$"; then
    echo "MeshLink ($PKG) is not installed on this device. Install the APK first." >&2
    exit 1
fi

echo "1/5 Granting READ_LOGS (detects copies in other apps)..."
adb_ shell pm grant "$PKG" android.permission.READ_LOGS
echo "2/5 Allowing 'Display over other apps' (reads the clipboard invisibly)..."
adb_ shell appops set "$PKG" SYSTEM_ALERT_WINDOW allow
echo "3/5 Exempting MeshLink from battery optimisation / background limits..."
adb_ shell cmd deviceidle whitelist "+$PKG" >/dev/null || true
adb_ shell cmd appops set "$PKG" RUN_ANY_IN_BACKGROUND allow || true
adb_ shell cmd appops set "$PKG" RUN_IN_BACKGROUND allow || true
if [ "$WITH_NOTIF" = 1 ]; then
    echo "4/5 Granting notification access..."
    adb_ shell cmd notification allow_listener "$PKG/$PKG.notif.MeshNotificationListener" || true
else
    echo "4/5 Skipping notification access (pass --with-notifications, or enable it in MeshLink > Setup)."
fi
echo "5/5 Restarting MeshLink..."
adb_ shell am force-stop "$PKG"
adb_ shell am start -n "$PKG/.ui.MainActivity" >/dev/null

echo
echo "Done. On the device: if Android asks \"Allow MeshLink to access all device logs?\", tap Allow."
echo "MeshLink > Setup shows \"Silent background clipboard: Active\" once it is working."
