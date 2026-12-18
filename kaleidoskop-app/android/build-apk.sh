#!/bin/sh
# Builds the Android app: the Rust library for phones (arm64) and the emulator (x86_64), packed together with
# the manifest, icon and glass pieces into a signed APK.
#   ./android/build-apk.sh            ->  android/out/kaleidoskop-v<version>.apk
# The version comes from Cargo.toml (1.1.0 -> versionName 1.1, versionCode 10100).
set -e
cd "$(dirname "$0")/.."
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
JAR="$(ls -d "$SDK"/platforms/android-* | sort -V | tail -1)/android.jar"
JAVA_HOME="${JAVA_HOME:-$(ls -d "$HOME"/.local/jdk/jdk-* 2>/dev/null | tail -1)}"
export ANDROID_HOME="$SDK" ANDROID_NDK_HOME="$NDK" JAVA_HOME PATH="$JAVA_HOME/bin:$HOME/.cargo/bin:$PATH"

OUT=android/out
rm -rf "$OUT/work" && mkdir -p "$OUT/work/lib"
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
NAME="$(echo "$VER" | cut -d. -f1-2)"
CODE="$(echo "$VER" | awk -F. '{print $1*10000 + $2*100 + $3}')"
# Package name: forks set their own with KALEIDOSKOP_PACKAGE, so their app can be installed next to the official one
export KALEIDOSKOP_PACKAGE="${KALEIDOSKOP_PACKAGE:-de.kaleidoskop.app}"
sed -e "s/android:versionCode=\"[0-9]*\"/android:versionCode=\"$CODE\"/" \
    -e "s/android:versionName=\"[^\"]*\"/android:versionName=\"$NAME\"/" \
    -e "s/package=\"[^\"]*\"/package=\"$KALEIDOSKOP_PACKAGE\"/" android/AndroidManifest.xml > "$OUT/work/AndroidManifest.xml"
APK="$OUT/kaleidoskop-v$NAME.apk"

echo "== Rust library"
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o "$OUT/work/lib" build --release --lib

echo "== Resources and manifest"
"$BT/aapt2" compile --dir android/res -o "$OUT/work/res.zip"
# Keep the glass pieces uncompressed: they are read directly at startup
"$BT/aapt2" link -o "$OUT/work/base.apk" -I "$JAR" --manifest "$OUT/work/AndroidManifest.xml" \
    -A android/assets -0 bin "$OUT/work/res.zip"

echo "== Packing libraries"
(cd "$OUT/work" && zip -q -0 -r base.apk lib)

echo "== Aligning and signing"
"$BT/zipalign" -P 16 -f 4 "$OUT/work/base.apk" "$OUT/work/aligned.apk"
# Release key (outside the repository!): KALEIDOSKOP_KEYSTORE, default ~/.android/kaleidoskop-release.jks,
# alias "kaleidoskop" (another one with KALEIDOSKOP_KEY_ALIAS). The password is read from KALEIDOSKOP_KS_PASS if
# set, otherwise apksigner asks for it.
# Without a release key the APK is signed with the development key – fine for testing, not for publishing:
# Android only installs updates signed with the same key as the installed app.
RKS="${KALEIDOSKOP_KEYSTORE:-$HOME/.android/kaleidoskop-release.jks}"
ALIAS="${KALEIDOSKOP_KEY_ALIAS:-kaleidoskop}"
if [ -f "$RKS" ]; then
    echo "   signing with the release key $RKS"
    if [ -n "$KALEIDOSKOP_KS_PASS" ]; then
        "$BT/apksigner" sign --ks "$RKS" --ks-key-alias "$ALIAS" --ks-pass env:KALEIDOSKOP_KS_PASS --out "$APK" "$OUT/work/aligned.apk"
    else
        "$BT/apksigner" sign --ks "$RKS" --ks-key-alias "$ALIAS" --out "$APK" "$OUT/work/aligned.apk"
    fi
else
    echo "   no release key found ($RKS): signing with the development key (for testing only)"
    KS="$HOME/.android/debug.keystore"
    if [ ! -f "$KS" ]; then
        mkdir -p "$HOME/.android"
        "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$KS" -storepass android -keypass android -alias androiddebugkey \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
    fi
    "$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android --out "$APK" "$OUT/work/aligned.apk"
fi
"$BT/apksigner" verify "$APK"
ls -la "$APK"
