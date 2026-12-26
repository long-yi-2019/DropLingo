"""Check the desktop IPC registration without a WebView."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
desktop = ROOT / "apps/desktop"
bridge = (desktop / "src/bridge.ts").read_text('utf8')
code = (desktop / "src-tauri/src/main.rs").read_text('utf8')
registered = set(re.findall(r'\b\w+\b',code.split("generate_handler![",1)[1].split("]",1)[0]))
used = set(re.findall(r"call(?:<[^>]+>)?\('([a-z_]+)'",bridge))
assert len(used) >= 35
assert not used - registered, sorted(used - registered)
print(f'PASS {len(used)} desktop commands registered')
