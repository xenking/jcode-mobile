#!/usr/bin/env python3
"""Stub model provider and transcription backend for device tests (no network, no keys).

OpenAI-compatible chat completions with prompt triggers, plus a subscription-style audio
transcription endpoint. Triggers (anywhere in the last user message):
  ASKTOOL      the model calls the `ask` tool with a long-option question
  SLOWSTREAM   a long, slow stream (for stop and queue tests)
  LONGREPLY    a long reply with wrapping text, code and a list
anything else answers "pong".
"""
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LONG = ("Это длинный ответ на русском языке, чтобы проверить перенос строк. " * 3
        + "\n\nA `long_inline_identifier_without_any_break_points_to_test_wrapping` and a URL "
        "https://example.com/a/very/long/path/that/never/breaks/index.html\n\n"
        "```rust\nfn main() { let value = compute(argument_one, argument_two, argument_three); }\n```\n\n"
        "- первый пункт\n- second item with **bold**\n")


def sse(handler, chunks):
    handler.send_response(200)
    handler.send_header("Content-Type", "text/event-stream")
    handler.send_header("Transfer-Encoding", "chunked")
    handler.end_headers()

    def write(data):
        raw = data.encode()
        handler.wfile.write(f"{len(raw):x}\r\n".encode() + raw + b"\r\n")
        handler.wfile.flush()

    try:
        for chunk, delay in chunks:
            write("data: " + json.dumps(chunk) + "\n\n")
            if delay:
                time.sleep(delay)
        write("data: [DONE]\n\n")
        handler.wfile.write(b"0\r\n\r\n")
        handler.wfile.flush()
    except (BrokenPipeError, ConnectionResetError):
        pass


def chunk(delta, finish=None):
    return {"id": "c1", "object": "chat.completion.chunk", "model": "stub",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}


def text_stream(pieces, delay=0.0):
    return ([(chunk({"role": "assistant", "content": ""}), 0)]
            + [(chunk({"content": p}), delay) for p in pieces] + [(chunk({}, "stop"), 0)])


def tool_stream(call_id, name, arguments):
    call = {"role": "assistant", "tool_calls": [{"index": 0, "id": call_id, "type": "function",
                                                 "function": {"name": name, "arguments": json.dumps(arguments)}}]}
    return [(chunk(call), 0), (chunk({}, "tool_calls"), 0)]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def reply_json(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.rstrip("/").endswith("/models"):
            self.reply_json({"object": "list", "data": [{"id": "stub-fast", "object": "model"}, {"id": "stub-slow", "object": "model"}]})
        else:  # also answers the subscription capability probe
            self.reply_json({"ok": True, "voice_transcription": True, "capabilities": ["voice_transcription"]})

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length else b""
        if "/audio/transcriptions" in self.path:
            return self.reply_json({"text": f"stub transcript of {len(raw)} audio bytes"})
        body = json.loads(raw or b"{}")
        messages = body.get("messages", [])
        last = messages[-1] if messages else {}
        text = json.dumps(last, ensure_ascii=False)
        if last.get("tool_call_id") == "call_auth_smoke":
            return sse(self, text_stream(["AUTH_TEST_OK"]))
        if "JCODE_TOOL_OK" in text and "AUTH_TEST_OK" in text:
            return sse(self, tool_stream("call_auth_smoke", "bash", {"command": "echo JCODE_TOOL_OK"}))
        if "AUTH_TEST_OK" in text:
            return sse(self, text_stream(["AUTH_TEST_OK"]))
        if last.get("role") == "tool":
            return sse(self, text_stream(["Done. " + LONG]))
        if "ASKTOOL" in text:
            args = {"questions": [{"question": "Which deployment strategy should we use for the staging environment, considering rollback constraints and the weekend freeze window?",
                                   "header": "Strategy", "allow_other": True, "options": [
                                       {"label": "Blue/green with a gradual traffic shift over several hours and automatic rollback", "description": "Safest, but needs double capacity."},
                                       {"label": "Rolling update"},
                                       {"label": "Выкатить сразу на всех пользователей без постепенного переключения"}]}]}
            return sse(self, tool_stream("call_ask", "ask", args))
        if "SLOWSTREAM" in text:
            return sse(self, text_stream([f"slow {i} " for i in range(120)], 0.25))
        if "LONGREPLY" in text:
            return sse(self, text_stream([LONG[i:i + 40] for i in range(0, len(LONG), 40)], 0.02))
        sse(self, text_stream(["pong"]))


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
