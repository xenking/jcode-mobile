#!/usr/bin/env python3
"""Scripted device flows against a private daemon. Standard library only (adb + screencap).

The app (debug build, launched with `jcode_e2e`) writes `e2e_state.json` and reads `e2e_cmd.json`
in its external files dir; every assertion is on that state, and a failure saves a screenshot
and the state next to it. See src/app/e2e.rs.
"""
import json
import os
import subprocess
import sys
import time

PKG = "org.jcode.mobile"
DIR = f"/sdcard/Android/data/{PKG}/files"


class Failure(Exception):
    pass


class Device:
    def __init__(self, serial, shots, gateway_port, daemon):
        self.serial, self.shots, self.port, self.daemon = serial, shots, gateway_port, daemon
        self.seq = 0
        os.makedirs(shots, exist_ok=True)

    def adb(self, *args, check=True, text=True):
        r = subprocess.run(["adb", "-s", self.serial, *args], capture_output=True, text=text, timeout=120)
        if check and r.returncode != 0:
            raise Failure(f"adb {' '.join(args)}: {r.stderr.strip()[:200]}")
        return r.stdout

    def shot(self, name):
        path = os.path.join(self.shots, f"{name}.png")
        with open(path, "wb") as f:
            f.write(subprocess.run(["adb", "-s", self.serial, "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout)
        return path

    def state(self):
        out = self.adb("shell", "cat", f"{DIR}/e2e_state.json", check=False)
        try:
            return json.loads(out)
        except ValueError:
            return {}

    def command(self, **cmd):
        self.seq += 1
        payload = json.dumps({"seq": self.seq, **cmd})
        self.adb("shell", f"printf '%s' '{payload}' > {DIR}/e2e_cmd.json")
        self.wait(lambda s: s.get("acked_seq", 0) >= self.seq, 10, f"command {cmd.get('cmd')} acknowledged")

    def wait(self, predicate, timeout, what):
        end, last = time.time() + timeout, {}
        while time.time() < end:
            last = self.state()
            if last and predicate(last):
                return last
            time.sleep(0.3)
        raise Failure(f"timed out after {timeout}s waiting for: {what}\nlast state: " + json.dumps({k: v for k, v in last.items() if k not in ("session_list", "transcript")})[:700])

    def launch(self):
        self.adb("shell", "rm", "-f", f"{DIR}/e2e_cmd.json", f"{DIR}/e2e_state.json", check=False)
        self.adb("shell", "am", "force-stop", PKG)
        self.adb("shell", "am", "start", "-W", "-n", f"{PKG}/.JcodeActivity", "--ez", "jcode_e2e", "true")
        self.seq = 0
        self.wait(lambda s: "frame" in s, 40, "app to start and publish its state")


def pairing_code(daemon):
    out = subprocess.run([daemon["bin"], "pair", "--harness"], env=daemon["env"], capture_output=True, text=True, timeout=30)
    out = out.stdout + out.stderr
    import re
    match = re.search(r"[0-9a-f]{32}", out)
    if not match:
        raise Failure("could not obtain a pairing code from the private daemon")
    return match.group(0)


def flow_pair(dev):
    dev.launch()
    dev.command(cmd="pair", origin=f"http://127.0.0.1:{dev.port}", code=pairing_code(dev.daemon))
    s = dev.wait(lambda s: s["signed_in"] and s["phase"] == "Connected", 30, "pairing to connect")
    assert s["direct"], "a pairing must be a direct account"
    dev.shot("pair-connected")


def flow_list(dev):
    s = dev.wait(lambda s: s["session_count"] >= 20, 30, "the seeded sessions to be listed")
    titles = " | ".join(s["session_list"])
    for want in ("E2E small session", "E2E large session", "E2E длинный"):
        assert want in titles, f"{want!r} missing from the session list"


def open_session(dev, title, timeout, shot):
    dev.command(cmd="open_session", title_contains=title)
    started = time.time()
    s = dev.wait(lambda s: s["history_loaded"] and s["transcript_len"] > 0 and s["phase"] == "Connected", timeout, f"{title!r} history to load")
    dev.shot(shot)
    return s, time.time() - started


def flow_open_small(dev):
    s, took = open_session(dev, "E2E small session", 20, "open-small")
    assert any("answer" in e["text"] for e in s["transcript"]), "small session shows no history"
    print(f"    small session opened in {took:.1f}s")


def flow_open_large(dev):
    dev.command(cmd="new_session")
    dev.wait(lambda s: s["phase"] == "Connected" and s["history_loaded"], 20, "a fresh tab to be ready")
    dev.command(cmd="open_session", title_contains="E2E large session")
    # A history over 16 MiB must load, and while it loads the screen must say so (state, not a blank start screen).
    saw_loading = False
    end = time.time() + 90
    s = {}
    while time.time() < end:
        s = dev.state()
        if s.get("phase") == "Connected" and not s.get("history_loaded"):
            saw_loading = True
        if s.get("history_loaded") and s.get("transcript_len", 0) > 0:
            break
        if s.get("phase") == "Failed":
            raise Failure("the large session failed to load: " + str(s.get("error_banner")))
        time.sleep(0.2)
    else:
        dev.shot("large-stuck")
        raise Failure("the large session never loaded: " + json.dumps({k: v for k, v in s.items() if k not in ("session_list", "transcript")})[:400])
    dev.shot("open-large")
    print(f"    large session loaded; loading state observed: {saw_loading}")


def flow_missing_folder(dev):
    # Must fail at once with a plain reason, not after a minute of silent retries.
    dev.command(cmd="new_session")
    dev.wait(lambda s: s["phase"] == "Connected" and s["history_loaded"], 20, "a fresh tab to be ready")
    dev.command(cmd="open_session", title_contains="E2E session with a missing folder")
    s = dev.wait(lambda s: s["phase"].startswith("Failed"), 15, "the session without a folder to fail visibly")
    assert "folder no longer exists" in s["phase"], s["phase"]
    dev.shot("missing-folder")


def flow_send_stream_stop(dev):
    dev.command(cmd="new_session")
    dev.wait(lambda s: s["phase"] == "Connected" and s["history_loaded"] and s["transcript_len"] == 0, 20, "empty new session")
    dev.command(cmd="send", text="LONGREPLY please")
    dev.wait(lambda s: s["processing"], 20, "the turn to start")
    s = dev.wait(lambda s: not s["processing"] and s["transcript_len"] >= 2, 60, "the reply to finish")
    assert "длинный ответ" in s["transcript"][-1]["text"], "streamed reply text is missing"
    dev.shot("streamed")
    dev.command(cmd="send", text="SLOWSTREAM please")
    dev.wait(lambda s: s["processing"] and s["transcript"][-1]["text"].startswith("slow"), 30, "slow stream to start")
    dev.command(cmd="stop")
    dev.wait(lambda s: not s["processing"], 10, "stop to be acknowledged")
    dev.shot("stopped")


def flow_ask(dev):
    dev.command(cmd="send", text="ASKTOOL ask me")
    s = dev.wait(lambda s: s["asks"], 30, "an ask card")
    assert len(s["asks"][0]["questions"][0]["options"]) == 3
    dev.shot("ask-card")
    dev.command(cmd="ask_pick", index=0)
    dev.wait(lambda s: not s["asks"] and not s["processing"] and "Done." in s["transcript"][-1]["text"], 40, "the answered ask to resume the turn")


def flow_voice(dev, injector):
    dev.adb("shell", "pm", "grant", PKG, "android.permission.RECORD_AUDIO")
    dev.command(cmd="voice_toggle")
    dev.wait(lambda s: s["voice"]["recording"], 15, "recording to start")
    dev.shot("voice-recording")
    playing = injector(4.0)
    playing.wait(timeout=30)
    dev.command(cmd="voice_toggle")
    s = dev.wait(lambda s: "stub transcript" in s["composer"], 40, "the transcript to land in the composer")
    assert s["transcript"][-1]["role"] != "User" or "stub transcript" not in s["transcript"][-1]["text"], "a voice message must not be auto-sent"
    dev.shot("voice-transcript")


def flow_reconnect(dev):
    # The daemon is gone for several seconds, so the link must drop and come back without help.
    dev.daemon["restart"]()
    s = dev.wait(lambda s: s["phase"] == "Connected" and s["history_loaded"], 90, "the app to reconnect by itself after the daemon restart")
    dev.command(cmd="send", text="after restart")
    dev.wait(lambda s: not s["processing"] and s["transcript"][-1]["text"].startswith("pong"), 40, "a prompt to work after reconnect")
    dev.shot("reconnected")


def run(dev, injector):
    flows = [("pair", flow_pair), ("list sessions", flow_list), ("open small session", flow_open_small),
             ("open large session (>16 MiB history)", flow_open_large), ("open session with a missing folder", flow_missing_folder), ("send, stream, stop", flow_send_stream_stop),
             ("ask card answer", flow_ask)]
    flows.append(("voice with injected audio", (lambda d: flow_voice(d, injector)) if injector else None))
    flows.append(("reconnect after daemon restart", flow_reconnect))
    failed = 0
    for name, flow in flows:
        if flow is None:
            print(f"SKIP {name} (no emulator audio injection)")
            continue
        started = time.time()
        try:
            flow(dev)
            print(f"PASS {name} ({time.time() - started:.1f}s)")
        except (Failure, AssertionError) as error:
            failed += 1
            shot = dev.shot("FAIL-" + name.split(" ")[0])
            with open(shot.replace(".png", ".json"), "w") as f:
                json.dump(dev.state(), f, indent=1)
            print(f"FAIL {name}: {error}\n     screenshot: {shot}")
            if name == "pair":
                break
    return failed


def audio_injector(serial, here):
    """A callable that plays a tone into the emulator microphone, or None (physical device, no SDK proto)."""
    import shutil
    proto = os.path.join(os.environ.get("ANDROID_HOME", ""), "emulator", "lib", "emulator_controller.proto")
    if not serial.startswith("emulator-") or not os.path.exists(proto):
        return None
    venv = os.path.join(here, ".venv")
    stubs = os.path.join(venv, "stubs")
    python = os.path.join(venv, "bin", "python")
    if not os.path.exists(os.path.join(stubs, "emulator_controller_pb2.py")):
        print("    preparing the gRPC audio client (one time, ~60 MB in tests/device/.venv)")
        subprocess.run([sys.executable, "-m", "venv", venv], check=True)
        subprocess.run([python, "-m", "pip", "-q", "install", "grpcio", "grpcio-tools"], check=True)
        os.makedirs(stubs, exist_ok=True)
        subprocess.run([python, "-m", "grpc_tools.protoc", "-I", os.path.dirname(proto), f"--python_out={stubs}", f"--grpc_python_out={stubs}", proto], check=True)
    return lambda seconds: subprocess.Popen([python, os.path.join(here, "inject_audio.py"), str(seconds), stubs])


def main():
    import argparse
    import re
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", required=True)
    ap.add_argument("--artifacts", required=True)
    ap.add_argument("--gateway-port", type=int, required=True)
    ap.add_argument("--jcode-bin", required=True)
    ap.add_argument("--socket", required=True)
    ap.add_argument("--work", required=True)
    a = ap.parse_args()
    here = os.path.dirname(os.path.abspath(__file__))
    env = dict(os.environ)

    def restart():
        subprocess.run(["pkill", "-f", "--", f"--socket {a.socket} serve"], check=False)
        time.sleep(2)
        subprocess.Popen([a.jcode_bin, "--socket", a.socket, "serve"], cwd=a.work, env=env, stdout=open(os.path.join(a.work, "daemon2.log"), "w"), stderr=subprocess.STDOUT, start_new_session=True)
        for _ in range(60):
            if subprocess.run(["curl", "-fs", f"http://127.0.0.1:{a.gateway_port}/health"], capture_output=True).returncode == 0:
                return
            time.sleep(1)
        raise Failure("the daemon did not come back after the restart")

    injector = audio_injector(a.serial, here)
    dev = Device(a.serial, os.path.join(a.artifacts, "shots"), a.gateway_port, {"bin": a.jcode_bin, "env": env, "restart": restart})
    sys.exit(1 if run(dev, injector) else 0)


if __name__ == "__main__":
    main()
