"""Offline protocol tests, using only locally generated SDK fixtures and metadata."""
import io
import json
import pickle
from pathlib import Path
import struct
import subprocess
import sys
import unittest
import zlib
from collections import defaultdict

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / "target/worker"


def frame(data):
    return struct.pack("<I", len(data)) + data


def run_worker(*messages):
    result = subprocess.run([RUNTIME / "python.exe", "-I", "-B", "-S", "worker.py"],
                            cwd=RUNTIME, input=b"".join(map(frame, messages)), timeout=12,
                            capture_output=True, check=True)
    output = io.BytesIO(result.stdout)
    replies = []
    for _ in messages:
        size, = struct.unpack("<I", output.read(4))
        reply = output.read(size)
        assert len(reply) == size
        replies.append(reply)
    assert not output.read()
    return replies


class WorkerTests(unittest.TestCase):
    def test_property_notices_travel_separately_from_script_source(self):
        notices = defaultdict(list, check_conflicting_properties=["first", "second"])
        data = pickle.dumps(({"key":"unlocked", "version":5003000,
                              "deferred_parse_errors":notices}, []))
        result, = run_worker(data)
        self.assertEqual(result[:5], b"~" + struct.pack("<I", 2))
        self.assertNotIn(b"first", result)

    def test_unknown_or_malformed_deferred_errors_are_never_downgraded(self):
        prop = "check_conflicting_properties"
        def payload(value):
            return pickle.dumps(({"key":"unlocked", "version":5003000,
                                  "deferred_parse_errors":value}, []))
        for result in run_worker(*(payload(value) for value in [
            {"unknown": ["bad"]}, {prop:["valid"], "other":["bad"]},
            {prop:[None]}, {prop:"bad"}, {prop:[]}, [prop], [],
        ])):
            self.assertTrue(result.startswith(b"-"), result[:50])

    def test_two_compiled_scripts_in_one_process(self):
        data = []
        for game in ("hello", "japanese"):
            path = ROOT / "target/v03-fixtures" / game / "compiled/game/script.rpyc"
            raw = path.read_bytes()
            self.assertEqual(raw[:10], b"RENPY RPC2")
            slot, offset, size = struct.unpack_from("<III", raw, 22)
            self.assertEqual(slot, 2)
            data.append(zlib.decompress(raw[offset:offset+size]))
        english, japanese = run_worker(*data)
        def unpack(reply):
            self.assertEqual(reply[:1], b"@")
            size, = struct.unpack_from("<I", reply, 1)
            meta = json.loads(reply[5:5 + size])
            self.assertFalse(meta["limited"])
            source = reply[5 + size:]
            self.assertEqual(source[:1], b"+")
            self.assertTrue(any(key.startswith("start_") for key, _ in meta["originals"]))
            return source, dict(meta["originals"])

        source, originals = unpack(english)
        self.assertIn(b"Good morning, [guest]!", source)
        self.assertIn("Good morning, [guest]!", originals.values())
        jp, _ = unpack(japanese)
        self.assertIn("列車に乗る", jp.decode())

    def test_rejects_wrong_shape_locks_and_invalid_objects(self):
        errors = run_worker(b"?", pickle.dumps({}), pickle.dumps(({"key":"locked"}, [])),
                            pickle.dumps(({"key":"unlocked", "version":0}, [])))
        self.assertTrue(all(e.startswith(b"-") for e in errors))
        self.assertEqual(errors[2], b"-locked")
        self.assertEqual(errors[3], b"-version")


if __name__ == "__main__":
    unittest.main()
