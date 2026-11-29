#!/usr/bin/env python3
"""Write a private JCODE_HOME with seeded sessions and a gateway-enabled config.

usage: seed_home.py HOME GATEWAY_PORT PROVIDER_PORT

Seeds sessions of different shapes, in general terms: one tiny, one medium, one whose history
exceeds 16 MiB (a single WebSocket frame over the gateway), long and Cyrillic titles, and
enough sessions to need scrolling. Titles are what the device test selects by.
"""
import json
import os
import sys
import time

home, gateway_port, provider_port = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
sessions = os.path.join(home, "sessions")
os.makedirs(sessions, exist_ok=True)
os.makedirs(os.path.join(home, "config", "jcode"), exist_ok=True)
now = int(time.time() * 1000)
stamp = "2026-01-01T00:00:00.000000Z"
counter = [0]


def mid():
    counter[0] += 1
    return f"message_{now}_{counter[0]:016d}"


def text_msg(role, text):
    return {"id": mid(), "role": role, "content": [{"type": "text", "text": text}], "display_role": None, "timestamp": stamp}


def tool_pair(output):
    call = f"call_{counter[0]}"
    return [
        {"id": mid(), "role": "assistant", "content": [{"type": "tool_use", "id": call, "name": "bash", "input": {"command": "cat big.log"}}], "timestamp": stamp},
        {"id": mid(), "role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": output}], "timestamp": stamp},
    ]


def write(index, animal, title, messages, working_dir):
    os.makedirs(working_dir, exist_ok=True)  # the daemon refuses to attach a session whose directory is gone
    sid = f"session_{animal}_{now + index}_{index:016x}"
    doc = {"id": sid, "title": title, "created_at": stamp, "updated_at": stamp, "messages": messages,
           "provider_key": "openai-compatible", "model": "stub-fast", "working_dir": working_dir,
           "short_name": animal, "status": "Closed", "saved": True, "is_debug": False, "env_snapshots": []}
    with open(os.path.join(sessions, sid + ".json"), "w") as f:
        json.dump(doc, f)
    return sid


def conversation(turns, output=None):
    out = []
    for i in range(turns):
        out.append(text_msg("user", f"question {i}"))
        out.append(text_msg("assistant", f"answer {i} " + "word " * 20))
        if output:
            out.extend(tool_pair(output))
    return out


os.makedirs("/tmp/jcode-e2e-dirs/project-one", exist_ok=True)
write(1, "gorilla", "E2E small session", conversation(2), "/tmp/jcode-e2e-dirs/project-one")
write(2, "heron", "E2E medium session", conversation(150, "line\n" * 40), "/tmp/jcode-e2e-dirs/project-one")
# Over 16 MiB of history in one frame: 700 tool results of about 30 KB (about 21 MB).
write(3, "lynx", "E2E large session", conversation(700, "x" * 30000), "/tmp/jcode-e2e-dirs/project-two")
write(4, "otter", "E2E длинный заголовок сессии на русском языке который не должен ломать список и обрезаться с многоточием", conversation(3), "/tmp/jcode-e2e-dirs/проект-на-русском")
write(5, "panda", "E2E " + "very long title without natural break points " * 4, conversation(3), "/tmp/jcode-e2e-dirs/deeply/nested/directory/with/a/long/path/for/truncation")
for i in range(6, 40):
    write(i, f"fox{i}", f"E2E filler session {i}", conversation(1), f"/tmp/jcode-e2e-dirs/filler-{i % 7}")

# A session whose folder has since been deleted: the daemon refuses to resume it.
write(40, "newt", "E2E session with a missing folder", conversation(2), "/tmp/jcode-e2e-dirs/removed-later")
import shutil
shutil.rmtree("/tmp/jcode-e2e-dirs/removed-later")

with open(os.path.join(home, "config.toml"), "w") as f:
    f.write(f'''[gateway]
enabled = true
bind_addr = "127.0.0.1"
port = {gateway_port}
harness_enabled = true
max_harness_connections = 8

[dictation]
backend = "subscription"
timeout_secs = 20
''')
with open(os.path.join(home, "config", "jcode", "config.toml"), "w") as f:
    f.write(open(os.path.join(home, "config.toml")).read())
print("seeded", len(os.listdir(sessions)), "sessions")
