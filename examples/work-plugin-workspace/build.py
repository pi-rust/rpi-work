"""Produce a deterministic two-panel archive, including the local SDK."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
sdk = base.parents[1] / 'crates/foundation/work-plugin-api/sdk/work.mjs'
with tarfile.open(sys.argv[1], 'x', format=tarfile.USTAR_FORMAT) as output:
    for name in ['plugin.json', 'panels/component.json', 'panels/client.json',
                 'panels/notes.html', 'panels/events.html', 'panels/client/app.mjs']:
        content = (sdk.read_bytes() + b'\n' + (base / 'app.mjs').read_bytes()
                   if name.endswith('.mjs') else (base / name).read_bytes())
        entry = tarfile.TarInfo(name)
        entry.size = len(content)
        output.addfile(entry, BytesIO(content))
