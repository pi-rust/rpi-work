"""Write the standalone Session Lab USTAR to stdout using only the standard library."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile


ROOT = Path(__file__).resolve().parent
FILES = ('plugin.json', 'panels/component.json', 'panels/client.json',
         'panels/client/panel.mjs', 'panels/client/panel.css',
         'panels/compare.html', 'panels/presets.html', 'panels/report.html')

if __name__ == '__main__':
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name in FILES:
            data = (ROOT / name).read_bytes()
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, BytesIO(data))
