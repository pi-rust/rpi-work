"""Emit a reproducible offline USTAR on stdout. Embed the repository SDK verbatim."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

ROOT = Path(__file__).resolve().parent
SDK = ROOT.parents[1] / 'crates/foundation/work-plugin-api/sdk/connectors.mjs'
MODULE = 'panels/client/panel.mjs'
FILES = ('plugin.json', 'panels/component.json', 'panels/client.json',
         'panels/connectors.html', MODULE)

if __name__ == '__main__':
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name in FILES:
            data = (ROOT / name).read_bytes()
            if name == MODULE:
                data = SDK.read_bytes() + b'\n' + data
            header = tarfile.TarInfo(name)
            header.size = len(data)
            archive.addfile(header, BytesIO(data))
