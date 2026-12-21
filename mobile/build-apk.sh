#!/usr/bin/env bash
# Build the Android app as a signed APK for 64-bit ARM phones (nearly every phone since
# 2017): dist/Emerald-Client_Android_arm64.apk. Used by both GitHub workflows.
#
# Needs ANDROID_HOME (the GitHub runners have it), Node, Rust with the
# aarch64-linux-android target, and Java 17.
#
# Signing: set ANDROID_KEYSTORE (base64 of a .jks file), ANDROID_KEYSTORE_PASSWORD and
# ANDROID_KEY_ALIAS to sign with a fixed key, so each build installs over the previous
# one. Without them a throwaway key is made, and updating means uninstalling first.
#
# VERSION (for example 2.4.0-nightly.36) and VERSION_CODE (a number that grows with each
# build) label the app in Android's settings; both are optional.
#
# STORE=play builds the Google Play version instead: dist/Emerald-Client_Android.aab, an
# app bundle for 64-bit ARM and x86 (Chromebooks). Play delivers its updates, so the in-app
# updater, its installer plugin and the permission to install apps are left out. It is its
# own app, ch.galitubeproductions.emerald (the APK is dev.emerald.mobile), so both can be
# installed side by side. Sign it with the Play upload key; Play requires VERSION_CODE to
# grow with every upload.
set -euo pipefail
cd "$(dirname "$0")"
play=$([[ "${STORE:-}" == play ]] && echo 1 || true)
# Read by src-tauri/build.rs (the `play` cfg) and by Vite (`PLAY` in src/api.ts).
export STORE="${STORE:-}" VITE_STORE="${STORE:-}"
# The Android package; it must match ANDROID_PACKAGE in src-tauri/src/lib.rs.
pkg=$([[ -n "$play" ]] && echo ch.galitubeproductions.emerald || echo dev.emerald.mobile)

: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
sdkmanager=$(ls "$ANDROID_HOME"/cmdline-tools/*/bin/sdkmanager | sort -V | tail -1)
ndk=$(ls -d "$ANDROID_HOME"/ndk/2[6-9].* 2>/dev/null | sort -V | tail -1 || true)
if [[ -z "$ndk" ]]; then
  yes | "$sdkmanager" --install "ndk;27.2.12479018" >/dev/null
  ndk="$ANDROID_HOME/ndk/27.2.12479018"
fi
export NDK_HOME="$ndk"
build_tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
echo "Using NDK $NDK_HOME and build tools $build_tools"

# The app's version as Android shows it. Tauri wants plain x.y.z here.
if [[ -n "${VERSION:-}" ]]; then
  # The full version (with -nightly.N) for the update check; see src/update.rs.
  export EMERALD_VERSION="$VERSION"
  tmp=$(mktemp)
  jq --arg v "${VERSION%%-*}" --argjson c "${VERSION_CODE:-1}" '.version = $v | .bundle.android.versionCode = $c' src-tauri/tauri.conf.json > "$tmp"
  mv "$tmp" src-tauri/tauri.conf.json
fi
if [[ "$pkg" != dev.emerald.mobile ]]; then
  tmp=$(mktemp)
  jq --arg id "$pkg" '.identifier = $id' src-tauri/tauri.conf.json > "$tmp"
  mv "$tmp" src-tauri/tauri.conf.json
fi

npm ci
# The Android Studio project (src-tauri/gen/android) is generated, not checked in.
rm -rf src-tauri/gen/android
npx tauri android init --ci
java=src-tauri/gen/android/app/src/main/java/${pkg//.//}
# The Kotlin files in android/ are written for dev.emerald.mobile; copy them into $pkg.
kotlin() { sed "s/^package dev\.emerald\.mobile\$/package $pkg/" "android/$1" > "$java/$1"; }
manifest=src-tauri/gen/android/app/src/main/AndroidManifest.xml
# In-app updates: the Kotlin half of the installer, and permission to hand an APK to
# Android's package installer. Not in the Play version.
if [[ -z "$play" ]]; then
  kotlin InstallerPlugin.kt
  grep -q REQUEST_INSTALL_PACKAGES "$manifest" ||
    sed -i 's#<application#<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />\n    <application#' "$manifest"
fi
# Markdown files opened from other apps (android/OpenFilePlugin.kt): Emerald is offered for
# Markdown and plain text files in "Open with", next to the other text editors.
kotlin OpenFilePlugin.kt
grep -q 'text/markdown' "$manifest" ||
  sed -i '0,/<\/activity>/s#</activity>#    <intent-filter>\n                <action android:name="android.intent.action.VIEW" />\n                <action android:name="android.intent.action.EDIT" />\n                <category android:name="android.intent.category.DEFAULT" />\n                <data android:scheme="content" />\n                <data android:scheme="file" />\n                <data android:mimeType="text/markdown" />\n                <data android:mimeType="text/x-markdown" />\n                <data android:mimeType="text/plain" />\n            </intent-filter>\n        </activity>#' "$manifest"
grep -q 'text/markdown' "$manifest"
# The scanner's flashlight, which needs CameraX at compile time (the scanner plugin brings
# the same version at run time).
kotlin TorchPlugin.kt
printf '\ndependencies {\n    implementation("androidx.camera:camera-core:1.5.1")\n}\n' >> src-tauri/gen/android/app/build.gradle.kts
# Room for the keyboard under the edge-to-edge window (see the file's comment).
grep -q 'class MainActivity : TauriActivity' "$java/MainActivity.kt"
kotlin MainActivity.kt
grep -q 'cache-path' src-tauri/gen/android/app/src/main/res/xml/file_paths.xml
# Tauri finds the plugin and its arguments by name, so the release shrinker must keep them.
printf '%s\n' "-keep class $pkg.InstallerPlugin { *; }" "-keep class $pkg.InstallArgs { *; }" \
  "-keep class $pkg.TorchPlugin { *; }" "-keep class $pkg.TorchArgs { *; }" \
  "-keep class $pkg.OpenFilePlugin { *; }" "-keep class $pkg.SaveFileArgs { *; }" \
  >> src-tauri/gen/android/app/proguard-rules.pro
# The QR scanner's ML Kit starts its parts by reflection, through their no-argument
# constructors. R8 (full mode) drops those constructors, ML Kit then never starts and the
# app crashed on the first camera frame. Keep them, and ML Kit's own classes.
printf '%s\n' '-keep class * implements com.google.firebase.components.ComponentRegistrar { public <init>(); }' \
  '-keep class com.google.mlkit.** { *; }' '-keep class com.google.android.gms.internal.mlkit_vision_** { *; }' \
  >> src-tauri/gen/android/app/proguard-rules.pro
npx tauri icon ../assets/emerald-512.png
# Launcher icons that look like the Play icon (android/make-icons.py): `tauri icon` fills the
# whole adaptive-icon foreground, so Android's mask cut into the gem.
cp -r android/res/. src-tauri/gen/android/app/src/main/res/

if [[ -n "$play" ]]; then
  : "${ANDROID_KEYSTORE:?The Play version must be signed with the upload key: set ANDROID_KEYSTORE}"
  if grep -q REQUEST_INSTALL_PACKAGES "$manifest"; then
    echo "The Play version must not ask to install apps." >&2
    exit 1
  fi
  npx tauri android build --aab --target aarch64 --target x86_64 --ci
  bundle=$(find src-tauri/gen/android/app/build/outputs/bundle -name '*release.aab' | head -1)
  test -s "$bundle"
  work=$(mktemp -d)
  base64 -d <<< "$ANDROID_KEYSTORE" > "$work/key.jks"
  mkdir -p ../dist
  out=../dist/Emerald-Client_Android.aab
  cp "$bundle" "$out"
  jarsigner -keystore "$work/key.jks" -storepass "$ANDROID_KEYSTORE_PASSWORD" \
    -sigalg SHA256withRSA -digestalg SHA-256 "$out" "${ANDROID_KEY_ALIAS:-emerald}" >/dev/null
  jarsigner -verify "$out" >/dev/null
  rm -rf "$work"
  ls -l "$out"
  exit 0
fi

npx tauri android build --apk --target aarch64 --ci

unsigned=$(find src-tauri/gen/android/app/build/outputs/apk -name '*release-unsigned.apk' | head -1)
test -s "$unsigned"

work=$(mktemp -d)
if [[ -n "${ANDROID_KEYSTORE:-}" ]]; then
  base64 -d <<< "$ANDROID_KEYSTORE" > "$work/key.jks"
  pass="$ANDROID_KEYSTORE_PASSWORD"
  alias="${ANDROID_KEY_ALIAS:-emerald}"
else
  echo "No ANDROID_KEYSTORE secret: signing with a throwaway key."
  pass=$(head -c 24 /dev/urandom | base64 | tr -d '/+=')
  alias=emerald
  keytool -genkeypair -keystore "$work/key.jks" -storepass "$pass" -keypass "$pass" -alias "$alias" \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Emerald nightly" >/dev/null
fi
"$build_tools/zipalign" -f -p 4 "$unsigned" "$work/aligned.apk"
mkdir -p ../dist
out=../dist/Emerald-Client_Android_arm64.apk
"$build_tools/apksigner" sign --ks "$work/key.jks" --ks-pass "pass:$pass" --key-pass "pass:$pass" --ks-key-alias "$alias" --out "$out" "$work/aligned.apk"
"$build_tools/apksigner" verify "$out"
rm -rf "$work"
ls -l "$out"
