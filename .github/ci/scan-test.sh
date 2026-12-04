#!/usr/bin/env bash
# Temporary: install the nightly APK in an emulator, open the QR scanner, collect the crash log.
set -x
mkdir -p out
adb install -r app.apk || { echo "::error::install failed"; exit 0; }
adb logcat -c
shot() { adb exec-out screencap -p > "out/$1.png"; }
tap() {
  for i in 1 2 3 4 5 6 7 8 9 10; do
    adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1; adb pull /sdcard/ui.xml out/ui.xml >/dev/null 2>&1
    xy=$(python3 .github/ci/find.py out/ui.xml "$1") && { adb shell input tap $xy; return 0; }
    sleep 3
  done
  echo "::warning::not found: $1"; cp out/ui.xml "out/ui-missing-$2.xml"; return 1
}
adb shell cmd uimode night yes
adb shell am start -n dev.emerald.mobile/.MainActivity; sleep 20; shot 01-start
tap "Get my notes" a; sleep 4; shot 02-connect
tap "Server address" k; sleep 3; shot 02b-keyboard-open
tap "Scan QR code" b; sleep 4; shot 03-after-scan-tap
tap "While using the app" c || tap "Allow" d; sleep 5; shot 04-after-allow
sleep 6; shot 05-later
adb shell dumpsys activity activities | grep -E "mResumedActivity|topResumedActivity" > out/top.txt
adb shell pidof dev.emerald.mobile > out/alive-after-scan.txt || echo DEAD > out/alive-after-scan.txt
sleep 3; shot 05b-scanner
tap "Close the scanner" x || adb shell input keyevent 4; sleep 3; shot 06-after-close
# The layout fixes, in dark mode.
adb shell cmd uimode night yes
adb shell am force-stop dev.emerald.mobile; adb shell am start -n dev.emerald.mobile/.MainActivity; sleep 15
tap "Start writing" e; sleep 6; shot 07-home
tap "Notes" f; sleep 3; shot 09-notes
tap "More" g; sleep 3; shot 10-more
tap "Search" h; sleep 4; shot 11-search-keyboard
adb shell input keyevent 111; sleep 3; shot 12-search-keyboard-closed
adb shell pidof dev.emerald.mobile || echo "::error::app process is gone after opening the scanner"
adb logcat -d | grep -E "ActivityManager.*emerald|Process .*emerald|emerald.*(died|killed|ANR)|libc .*Fatal|DEBUG .*(signal|Abort|#0[0-9])|lowmemorykiller|TorchPlugin|BarcodeScanner|CameraX|Camera2" | tail -40 > out/am.txt
tr '\n' '|' < out/am.txt | head -c 6000 | sed 's/^/::error title=am::/'; echo
adb logcat -d -b crash > out/crash.txt; adb logcat -d > out/logcat.txt
grep -E "AndroidRuntime|FATAL|Exception|barcodescanner|camera" out/logcat.txt | head -80 > out/interesting.txt
echo "::group::crash buffer"; cat out/crash.txt; echo "::endgroup::"
head -c 3500 out/crash.txt | tr '\n' '|' | sed 's/^/::error title=crash::/'; echo
# The scanner from Settings, on a phone that already has a vault (the common case).
tap "More" m; sleep 3
tap "Settings" n; sleep 3
tap "Vaults" o; sleep 3; shot 13-vaults
tap "Open from server" p; sleep 3; shot 14-open-from-server
tap "Scan QR code" q; sleep 6; shot 15-scanner-from-settings
adb shell pidof dev.emerald.mobile > out/alive-from-settings.txt || echo DEAD > out/alive-from-settings.txt
tap "Close the scanner" r || adb shell input keyevent 4; sleep 3; shot 16-closed
adb logcat -d -b crash > out/crash2.txt
