"""Builds the WebAssembly module and puts it next to the web page.

    python scripts/build_web.py

Needs the Rust target once: rustup target add wasm32-unknown-unknown
"""

import gzip
import os
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"

env = dict(os.environ)
# Build scripts run on my computer and not in the browser, so they need the dlltool
# from the README. The setting in .cargo/config.toml does not reach them as soon as
# there is a --target, but they do look for a dlltool.exe in the PATH.
env["PATH"] += os.pathsep + str(ROOT / ".cargo")
subprocess.run(["cargo", "build", "--locked", "--profile", "web", "--target", TARGET, "-p", "demo-web"],
               cwd=ROOT, env=env, check=True)

built = ROOT / "target" / TARGET / "web" / "demo_web.wasm"
shutil.copyfile(built, ROOT / "web" / "cs2demo.wasm")
data = built.read_bytes()
print(f"web/cs2demo.wasm: {len(data) / 1024:.0f} KB, {len(gzip.compress(data)) / 1024:.0f} KB as gzip")
