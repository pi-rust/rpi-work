"""Build a self-contained controls example without fetching any dependencies."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
sdk = base.parents[1] / 'crates/foundation/work-plugin-api/sdk/work.mjs'
files = {name: (base / name).read_bytes() for name in (
    'plugin.json', 'panels/component.json', 'panels/client.json', 'panels/counter.html'
)}
files['panels/client/counter.mjs'] = sdk.read_bytes() + b'\n' + (base / 'counter.mjs').read_bytes()
with tarfile.open(sys.argv[1], 'x', format=tarfile.USTAR_FORMAT) as archive:
    for name, data in files.items():
        item = tarfile.TarInfo(name)
        item.size = len(data)
        archive.addfile(item, BytesIO(data))
