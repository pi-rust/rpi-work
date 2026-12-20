"""Build one reproducible USTAR from the checked-in SDK and example module."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

root = Path(__file__).resolve().parent
sdk = root.parents[1] / 'crates/foundation/work-plugin-api/sdk/work.mjs'
with tarfile.open(sys.argv[1], 'x', format=tarfile.USTAR_FORMAT) as tar:
    for name in ['plugin.json', 'panels/component.json', 'panels/client.json',
                 'panels/reader.html', 'panels/client/reader.mjs']:
        data = ((sdk.read_bytes() + b'\n' + (root / 'reader.mjs').read_bytes())
                if name.endswith('.mjs') else (root / name).read_bytes())
        header = tarfile.TarInfo(name)
        header.size = len(data)
        tar.addfile(header, BytesIO(data))
