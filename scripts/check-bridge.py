"""Exercise the packaged shared library using only its public ABI."""
import ctypes as c
import json
from pathlib import Path
import sys

lib = c.CDLL(str(Path(sys.argv[1]).resolve(strict=True)))
lib.luma_request_v1.argtypes = [c.c_char_p, c.c_size_t]
lib.luma_request_v1.restype = c.c_void_p
lib.luma_free_v1.argtypes = [c.c_void_p]
lib.luma_free_v1.restype = None
lib.luma_rgba_v1.argtypes = [c.c_uint32, c.c_uint32, c.c_void_p, c.c_size_t]
lib.luma_rgba_v1.restype = c.c_uint8
assert lib.luma_godot_init


def call(op, **args):
    data = json.dumps(dict(op=op, **args), ensure_ascii=False).encode()
    reply = lib.luma_request_v1(data, len(data))
    assert reply
    try:
        result = json.loads(c.string_at(reply))
    finally:
        lib.luma_free_v1(reply)
    assert "error" not in result, result
    return result


frame = call("open", path=str(Path(sys.argv[2]).resolve(strict=True)))
assert frame["bundle"]["protocol"] == 1
assert frame["bundle"]["ticks_per_second"] == 120000
if len(sys.argv) > 3:
    assert frame["bundle"]["runtime_version"] == sys.argv[3]
actor = frame["id"]
asset = frame["bundle"]["assets"][0]
size = asset["width"] * asset["height"] * 4
pixels = c.create_string_buffer(size)
assert not lib.luma_rgba_v1(actor, 0, pixels, size - 1)
assert lib.luma_rgba_v1(actor, 0, pixels, size) and any(pixels.raw)
call("play", id=actor, track=0, clip="Walk", looping=True)
frame = call("advance", id=actor, ticks=12345)
assert frame["tracks"][0]["tick"] == 12345 and frame["draws"]
call("close", id=actor)
print("Packaged native runtime passed texture and playback checks.")
