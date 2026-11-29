#!/usr/bin/env python3
"""Play a tone into the emulator's virtual microphone over its gRPC controller (port 8554).

usage: inject_audio.py SECONDS STUB_DIR   (needs grpcio; see driver.py for the venv bootstrap)
"""
import math
import struct
import sys
import time

sys.path.insert(0, sys.argv[2])
import emulator_controller_pb2 as pb  # noqa: E402
import emulator_controller_pb2_grpc as pbg  # noqa: E402
import grpc  # noqa: E402

seconds, rate = float(sys.argv[1]), 16000
stub = pbg.EmulatorControllerStub(grpc.insecure_channel("localhost:8554"))
fmt = pb.AudioFormat(samplingRate=rate, channels=pb.AudioFormat.Mono, format=pb.AudioFormat.AUD_FMT_S16, mode=pb.AudioFormat.MODE_REAL_TIME)
step = int(rate * 0.02)


def packets():
    t = 0
    for i in range(int(seconds * rate / step)):
        pcm = b"".join(struct.pack("<h", int(9000 * math.sin(2 * math.pi * (220 + 110 * ((i // 10) % 4)) * (t + k) / rate))) for k in range(step))
        t += step
        yield pb.AudioPacket(format=fmt, timestamp=int(time.time() * 1e6), audio=pcm)
        time.sleep(0.02)


stub.injectAudio(packets())
