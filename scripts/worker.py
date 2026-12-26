"""DropLingo's isolated RPC2 helper. Only framed AST data is accepted on stdin."""
import io
import struct
import sys
from collections import defaultdict

import decompiler
from decompiler.renpycompat import pickle_safe_loads

LIMIT = 64 * 1024 * 1024


def recover(data):
    # unrpyc's restricted loader represents Ren'Py objects as inert stand-ins.
    # Do not use a general pickle loader or import a Ren'Py/game installation.
    metadata, statements = pickle_safe_loads(data)
    if type(metadata) is not dict or type(statements) is not list:
        return b"-invalid"
    if metadata.get("key") != "unlocked":
        return b"-locked"
    if metadata.get("version") != 5003000:
        return b"-version"
    deferred = metadata.get("deferred_parse_errors", {})
    if type(deferred) not in (dict, defaultdict):
        return b"-invalid"
    prefix = b"+"
    if deferred:
        # The Rust scanner must still verify the bundled parser's policy and
        # any game overrides. Never put diagnostics into recovered script text.
        if set(deferred) != {"check_conflicting_properties"}:
            return b"-deferred"
        notices = deferred["check_conflicting_properties"]
        if type(notices) is not list or not notices or any(
                type(item) is not str or not item for item in notices):
            return b"-invalid"
        prefix = b"~" + struct.pack("<I", len(notices))
    output = io.StringIO()
    options = decompiler.Options(log=[])
    decompiler.pprint(output, statements, options)
    if options.log:
        return b"-unsupported"
    script = output.getvalue().encode("utf-8")
    return prefix + script if len(prefix) + len(script) <= LIMIT else b"-large"


def main():
    reader, writer = sys.stdin.buffer, sys.stdout.buffer
    while True:
        header = reader.read(4)
        if len(header) != 4:
            return
        length, = struct.unpack("<I", header)
        if not 0 < length <= LIMIT:
            return
        body = reader.read(length)
        if len(body) != length:
            return
        try:
            reply = recover(body)
        except Exception:
            reply = b"-invalid"
        writer.write(struct.pack("<I", len(reply)))
        writer.write(reply)
        writer.flush()
        del body, reply


if __name__ == "__main__":
    main()
