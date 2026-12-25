#!/usr/bin/env bash
# Build an ARM64 QA13 package with an isolated app id and the existing QA signer.
# Does not install the APK, change a release channel, or include credentials.
set -euo pipefail
HERE="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
CRATE="$ROOT/crates/aqua-client-ui"
PACKAGE="${QA13_PACKAGE:-app.aquamarine.qa13local}"
VERSION_CODE="${QA13_VERSION_CODE:-200000000}"
KEYSTORE="${QA13_KEYSTORE:-}"
PASS_FILE="${QA13_PASS_FILE:-}"
OUT="${QA13_OUTPUT:-$HERE/out/Aquamarine-2.0.0-QA13.apk}"

fail() { echo "[qa13] $*" >&2; exit 1; }
[[ "$PACKAGE" =~ ^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$ ]] || fail "invalid QA13_PACKAGE"
[[ "$VERSION_CODE" =~ ^[0-9]+$ ]] || fail "QA13_VERSION_CODE must be numeric"
[[ -n "$KEYSTORE" && -r "$KEYSTORE" ]] || fail "set QA13_KEYSTORE to the existing QA13 keystore"
[[ -n "$PASS_FILE" && -r "$PASS_FILE" ]] || fail "set QA13_PASS_FILE to the existing protected passphrase file"

cd "$CRATE"
if [[ ! -f gen/android/app/build.gradle.kts ]]; then
  cargo tauri android init --config "{\"identifier\":\"$PACKAGE\",\"bundle\":{\"android\":{\"versionCode\":$VERSION_CODE}}}" --ci --skip-targets-install
fi
bash "$HERE/patch-project.sh"

# Tauri generates package-scoped Android classes from the QA identifier. The
# copied Aquamarine native classes must keep their production Java package for
# JNI symbol names, while R/TauriActivity and manifest components use explicit
# qualified names. All edits below are confined to ignored gen/android files.
python3 - "$PACKAGE" <<'PY'
from pathlib import Path
import re, sys
package = sys.argv[1]
root = Path("gen/android/app")
gradle = (root / "build.gradle.kts").read_text()
m = re.search(r"(?m)^\s*namespace\s*=\s*\"([^\"]+)\"", gradle)
if not m:
    raise SystemExit("QA13: Android namespace missing from generated build.gradle.kts")
namespace = m.group(1)
if namespace != package:
    raise SystemExit(f"QA13: generated namespace {namespace!r} does not match {package!r}")
source = root / "src/main/java"
native_pkg = "app.aquamarine.messenger"
for path in source.rglob("*.kt"):
    text = path.read_text()
    if not text.startswith(f"package {native_pkg}\n"):
        continue
    imports = []
    if "R." in text and f"import {namespace}.R" not in text:
        imports.append(f"import {namespace}.R")
    if path.name == "MainActivity.kt" and namespace != native_pkg and f"import {namespace}.TauriActivity" not in text:
        imports.append(f"import {namespace}.TauriActivity")
    if imports:
        text = text.replace(f"package {native_pkg}\n", f"package {native_pkg}\n\n" + "\n".join(imports) + "\n", 1)
        path.write_text(text)
for path in source.rglob("*.java"):
    text = path.read_text()
    if not text.startswith(f"package {native_pkg};"):
        continue
    if "R." in text and f"import {namespace}.R;" not in text:
        text = text.replace(f"package {native_pkg};", f"package {native_pkg};\n\nimport {namespace}.R;", 1)
        path.write_text(text)
manifest = root / "src/main/AndroidManifest.xml"
text = manifest.read_text()
for cls in ("MainActivity", "AquaRelayService", "AquaScreenService", "AquaSyncService", "AquaCallService", "AquaBootReceiver", "AquaPushReceiver", "AquaWidget", "AquaFcmReceiver", "AquaFcmJob"):
    text = text.replace(f'android:name=".{cls}"', f'android:name="{native_pkg}.{cls}"')
manifest.write_text(text)
PY

# The user's phone is arm64; avoid producing unused emulator/native slices.
python3 - <<'PY'
from pathlib import Path
p = Path("gen/android/gradle.properties")
text = p.read_text()
values = {"abiList": "arm64-v8a", "archList": "arm64", "targetList": "aarch64"}
for key, value in values.items():
    import re
    line = f"{key}={value}"
    if re.search(rf"(?m)^{key}=.*$", text):
        text = re.sub(rf"(?m)^{key}=.*$", line, text)
    else:
        text += f"\n{line}\n"
p.write_text(text)
PY

CONFIG="$(mktemp)"
trap 'rm -f "$CONFIG"' EXIT
printf '{"identifier":"%s","bundle":{"android":{"versionCode":%s}}}\n' "$PACKAGE" "$VERSION_CODE" > "$CONFIG"
cargo tauri android build --target aarch64 --config "$CONFIG"

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
[[ -n "$SDK" ]] || fail "ANDROID_HOME or ANDROID_SDK_ROOT is required"
BT="$(find "$SDK/build-tools" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' | sort -V | tail -1)"
[[ -n "$BT" ]] || fail "Android build-tools not found"
BT="$SDK/build-tools/$BT"
SRC="gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk"
[[ -f "$SRC" ]] || fail "unsigned release APK missing: $SRC"
mkdir -p "$(dirname "$OUT")"
ALIGNED="$OUT.aligned"
trap 'rm -f "$CONFIG" "$ALIGNED"' EXIT
"$BT/zipalign" -f -p 4 "$SRC" "$ALIGNED"
"$BT/apksigner" sign --ks "$KEYSTORE" --ks-pass "file:$PASS_FILE" --out "$OUT" "$ALIGNED"
rm -f "$ALIGNED"
"$BT/apksigner" verify "$OUT"
BADGING="$("$BT/aapt" dump badging "$OUT")"
grep -Fq "package: name='$PACKAGE' versionCode='$VERSION_CODE'" <<<"$BADGING" || fail "APK package/version mismatch"
ENTRIES="$(unzip -l "$OUT")"
grep -Fq 'lib/arm64-v8a/libaqua_client_ui_lib.so' <<<"$ENTRIES" || fail "arm64-v8a Rust library missing"
echo "[qa13] artifact: $OUT"
sha256sum "$OUT"
