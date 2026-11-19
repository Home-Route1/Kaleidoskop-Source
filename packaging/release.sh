#!/bin/sh
# Builds all release files into dist/ – without any source code:
#   dist/kaleidoskop-v<version>-linux-x86_64.tar.gz   Linux programs, browser version, glass pieces, APK
#   dist/kaleidoskop-v<version>-android.apk           Android app
#   dist/kaleidoskop-v<version>.html                  browser version on its own
#   dist/THIRD-PARTY-NOTICES.md                       licenses of all components built into the programs
# The version comes from kaleidoskop-app/Cargo.toml.
#
# Requirements: rustup with the targets x86_64-unknown-linux-musl, aarch64-linux-android and x86_64-linux-android,
# cargo-zigbuild and cargo-ndk, the Android SDK (see android/build-apk.sh), python3.
# If zig is missing, it is installed once into .tools/ (pip package ziglang).
set -e
root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/kaleidoskop-app"
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' "$app/Cargo.toml" | head -1)"
v="$(echo "$ver" | cut -d. -f1-2)"
name="kaleidoskop-v$v"
dist="$root/dist"
stage="$dist/stage/$name"
export PATH="$HOME/.cargo/bin:$PATH"

# zig builds the Linux version against an old glibc, so it runs on Ubuntu 20.04 and newer
if ! command -v zig >/dev/null 2>&1; then
    if [ ! -x "$root/.tools/zig/bin/zig" ]; then
        echo "== Setting up zig"
        python3 -m venv "$root/.tools/zig-venv"
        "$root/.tools/zig-venv/bin/pip" install -q ziglang
        mkdir -p "$root/.tools/zig/bin"
        printf '#!/bin/sh\nexec "%s" -m ziglang "$@"\n' "$root/.tools/zig-venv/bin/python" > "$root/.tools/zig/bin/zig"
        chmod +x "$root/.tools/zig/bin/zig"
    fi
    export PATH="$root/.tools/zig/bin:$PATH"
fi

# Public releases must be signed with the release key (see android/build-apk.sh), never with the development key
rks="${KALEIDOSKOP_KEYSTORE:-$HOME/.android/kaleidoskop-release.jks}"
if [ ! -f "$rks" ] && [ -z "$KALEIDOSKOP_DEBUG_SIGN" ]; then
    echo "Error: release key $rks not found. Create it first (see README.md, \"Android signing\")," >&2
    echo "or set KALEIDOSKOP_DEBUG_SIGN=1 for a test build signed with the development key." >&2
    exit 1
fi

echo "== Kaleidoskop $ver"
cd "$app"
echo "== Linux (glibc 2.31)"
cargo zigbuild --release --bin kaleidoskop-app --target x86_64-unknown-linux-gnu.2.31
echo "== Terminal (static)"
cargo build --release --bin kaleidoskop-term --target x86_64-unknown-linux-musl
echo "== Android"
./android/build-apk.sh
if [ -z "$KALEIDOSKOP_DEBUG_SIGN" ]; then
    # Check the signature; if it cannot be checked, stop rather than let it pass
    sdk="${ANDROID_HOME:-$HOME/Android/Sdk}"
    bt="$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)"
    jh="${JAVA_HOME:-$(ls -d "$HOME"/.local/jdk/jdk-* 2>/dev/null | tail -1)}"
    certs="$(JAVA_HOME="$jh" PATH="$jh/bin:$PATH" "$bt/apksigner" verify --print-certs "android/out/kaleidoskop-v$v.apk")" || {
        echo "Error: could not verify the APK signature" >&2
        exit 1
    }
    if echo "$certs" | grep -q "CN=Android Debug"; then
        echo "Error: the APK is signed with the development key" >&2
        exit 1
    fi
    echo "$certs" | grep "certificate DN" | head -1
fi
echo "== Third-party notices"
mkdir -p "$dist"
python3 tools/third_party_notices.py "$app" > "$dist/notices.tmp"

echo "== Assembling the package"
rm -rf "$dist/stage"
mkdir -p "$stage/assets" "$stage/android"
strip -o "$stage/kaleidoskop" target/x86_64-unknown-linux-gnu/release/kaleidoskop-app
strip -o "$stage/kaleidoskop-term" target/x86_64-unknown-linux-musl/release/kaleidoskop-term
cp web/kaleidoskop.html "$stage/"
cp assets/pieces.json assets/pieces.bin assets/icon.png "$stage/assets/"
cp "android/out/kaleidoskop-v$v.apk" "$stage/android/"
cp "$root/packaging/install.sh" "$root/packaging/uninstall.sh" "$stage/"
cp "$root/packaging/INSTALL.md" "$stage/INSTALL.md"
sed "s/@VERSION@/$v/g" "$root/packaging/README.md" > "$stage/README.md"
cp "$root/packaging/LICENSE-binaries.txt" "$stage/LICENSE.txt"
mv "$dist/notices.tmp" "$stage/THIRD-PARTY-NOTICES.md"
chmod +x "$stage/kaleidoskop" "$stage/kaleidoskop-term" "$stage/install.sh" "$stage/uninstall.sh"

# Safety net: no source code in the package
if find "$stage" -name '*.rs' -o -name '*.wgsl' -o -name 'Cargo.toml' -o -name '*.py' | grep -q .; then
    echo "Error: source code found in the package" >&2
    exit 1
fi

tar -C "$dist/stage" --owner=0 --group=0 -czf "$dist/$name-linux-x86_64.tar.gz" "$name"
cp "android/out/kaleidoskop-v$v.apk" "$dist/$name-android.apk"
cp web/kaleidoskop.html "$dist/$name.html"
cp "$stage/THIRD-PARTY-NOTICES.md" "$dist/THIRD-PARTY-NOTICES.md"
rm -rf "$dist/stage"
ls -la "$dist"
