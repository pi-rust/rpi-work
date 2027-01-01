"""Build a deterministic offline USTAR on stdout with the repository's panel SDK."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

ROOT = Path(__file__).resolve().parent
SDK = ROOT.parents[1] / 'crates/foundation/work-plugin-api/sdk/work.mjs'
FILES = ('plugin.json', 'panels/component.json', 'panels/client.json',
         'panels/jobs.html', 'background/main.js', 'panels/client/jobs.mjs')

if __name__ == '__main__':
    shared = (ROOT / 'sum.js').read_bytes() + b'\n'
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name in FILES:
            data = (ROOT / name).read_bytes()
            if name.endswith(('.js', '.mjs')):
                data = shared + data
            if name.endswith('.mjs'):
                data = SDK.read_bytes() + b'\n' + data
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, BytesIO(data))
