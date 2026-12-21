"""Build the optional example against the SDK in a specified native checkout."""
import json
from pathlib import Path
import subprocess
import sys

if len(sys.argv) != 3:
    raise SystemExit('usage: build-live.py <pi-rust checkout> <new output directory>')
sdk = (Path(sys.argv[1]) / 'crates/rpi-plugin-sdk').resolve(strict=True)
if 'pub fn update_tool_live(' not in (sdk / 'src/lib.rs').read_text(encoding='utf-8'):
    raise SystemExit('This example needs a pi-rust checkout with update_tool_live')
source = Path(__file__).resolve().parent / 'src/live.rs'
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=False)
(output / 'Cargo.toml').write_text(f'''[workspace]
[package]
name = "work-native-live"
version = "1.0.0"
edition = "2021"
publish = false
[lib]
path = {json.dumps(str(source), ensure_ascii=False)}
crate-type = ["cdylib"]
[dependencies]
rpi-plugin-sdk = {{ path = {json.dumps(str(sdk), ensure_ascii=False)} }}
serde_json = "1"
''', encoding='utf-8')
subprocess.run(['cargo', 'build', '--target-dir', 'target'], cwd=output, check=True)
