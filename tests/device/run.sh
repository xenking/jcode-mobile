#!/usr/bin/env bash
# One-command device test: boots an emulator (or uses the attached device), installs a debug
# build, seeds a private daemon (own JCODE_HOME and socket, stub provider and transcription
# backend, no accounts and nothing from your real setup) and runs the flows in driver.py.
#
#   tests/device/run.sh            # build, boot if needed, run
#   JCODE_E2E_APK=path tests/device/run.sh   # reuse an APK
#   JCODE_BIN=path/to/jcode ANDROID_SERIAL=emulator-5554 tests/device/run.sh
#
# Needs: Android SDK (ANDROID_HOME, platform-tools, emulator + an AVD named $JCODE_E2E_AVD
# unless a device is attached), a `jcode` binary that serves the Harness gateway (>= the
# version in Cargo.toml for voice), and python3. Artifacts: tests/device/artifacts/.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
JCODE_BIN="${JCODE_BIN:-$(command -v jcode)}"
AVD="${JCODE_E2E_AVD:-jm-tall}"
# Outside the OS's ephemeral range, so a port freed by a daemon restart is not taken by a stray connection.
free_port() { python3 - <<'PY'
import random, socket
while True:
    port = random.randint(20000, 29999)
    with socket.socket() as s:
        if s.connect_ex(("127.0.0.1", port)) != 0:
            print(port)
            break
PY
}
GATEWAY_PORT="${JCODE_E2E_GATEWAY_PORT:-$(free_port)}"
PROVIDER_PORT="${JCODE_E2E_PROVIDER_PORT:-$(free_port)}"
ART="$HERE/artifacts"; mkdir -p "$ART"
WORK="$(mktemp -d /tmp/jcode-e2e.XXXXXX)"; chmod 700 "$WORK"
SOCKET="$WORK/d.sock"
export JCODE_HOME="$WORK/home" TMPDIR="$WORK/tmp" JCODE_TEST_SESSION=1 JCODE_API_KEY=stub-key JCODE_API_BASE="http://127.0.0.1:$PROVIDER_PORT/v1"
export JCODE_GATEWAY_ENABLED=1  # A custom-socket daemon opts in explicitly.
mkdir -m 700 -p "$JCODE_HOME" "$TMPDIR"
EMU_PID=""; PIDS=()
cleanup() {
  for p in "${PIDS[@]:-}"; do [[ -n "$p" ]] && kill "$p" 2>/dev/null || true; done
  [[ -n "$EMU_PID" ]] && { adb -s "$SERIAL" emu kill >/dev/null 2>&1 || true; }
  pkill -f -- "--socket $SOCKET serve" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# 1. Device.
SERIAL="${ANDROID_SERIAL:-$(adb devices | awk '/\tdevice$/ {print $1; exit}')}"
if [[ -z "$SERIAL" ]]; then
  echo "booting emulator $AVD (headless)"
  emulator -avd "$AVD" -no-window -no-boot-anim -gpu swiftshader_indirect -no-snapshot -grpc 8554 >"$ART/emulator.log" 2>&1 &
  EMU_PID=$!
  adb wait-for-device
  SERIAL="$(adb devices | awk '/\tdevice$/ {print $1; exit}')"
  until [[ "$(adb -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]]; do sleep 2; done
fi
export ANDROID_SERIAL="$SERIAL"
echo "device: $SERIAL"

# 2. APK (debug build: it carries the test hook, release builds do not).
APK="${JCODE_E2E_APK:-$ROOT/target/android/JcodeMobile.apk}"
if [[ -z "${JCODE_E2E_APK:-}" ]]; then
  (cd "$ROOT" && ANDROID_PROFILE=debug scripts/android-build.sh)
fi
adb install -r "$APK" >/dev/null
adb shell pm clear org.jcode.mobile >/dev/null
# Granted up front: a permission dialog takes the foreground, and the app only records while resumed.
for permission in POST_NOTIFICATIONS RECORD_AUDIO; do adb shell pm grant org.jcode.mobile "android.permission.$permission" 2>/dev/null || true; done
adb shell svc power stayon true; adb shell input keyevent KEYCODE_WAKEUP; adb shell wm dismiss-keyguard 2>/dev/null || true
adb reverse "tcp:$GATEWAY_PORT" "tcp:$GATEWAY_PORT" >/dev/null

# 3. Private daemon with seeded sessions and stub backends.
python3 "$HERE/fake_provider.py" "$PROVIDER_PORT" & PIDS+=($!)
python3 "$HERE/seed_home.py" "$JCODE_HOME" "$GATEWAY_PORT" "$PROVIDER_PORT"
printf 'stub-key\n' | "$JCODE_BIN" login --provider openai-compatible --api-base "http://127.0.0.1:$PROVIDER_PORT/v1" --api-key - --model stub-fast >/dev/null 2>&1 || true
start_daemon() {
  (cd "$WORK" && nohup "$JCODE_BIN" --socket "$SOCKET" serve >"$WORK/daemon.log" 2>&1 &)
  for _ in $(seq 1 60); do curl -fs "http://127.0.0.1:$GATEWAY_PORT/health" >/dev/null 2>&1 && return 0; sleep 1; done
  echo "daemon did not come up; see $WORK/daemon.log" >&2; tail -5 "$WORK/daemon.log" >&2; return 1
}
start_daemon
echo "daemon up (isolated home, socket and gateway :$GATEWAY_PORT)"

# 4. Flows.
STATUS=0
python3 "$HERE/driver.py" --serial "$SERIAL" --artifacts "$ART" --gateway-port "$GATEWAY_PORT" \
  --jcode-bin "$JCODE_BIN" --socket "$SOCKET" --work "$WORK" || STATUS=$?
echo "artifacts: $ART"
exit "$STATUS"
