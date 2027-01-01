"""Write the demo archive to stdout. --legacy builds a schema 1 producer."""
import argparse
import io
import json
from pathlib import Path
import sys
import tarfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--legacy', action='store_true')
legacy = parser.parse_args().legacy
root = Path(__file__).resolve().parent
clients = json.loads((root / 'panels/client.json').read_text(encoding='utf-8'))
files = {'plugin.json', 'panels/component.json', 'panels/client.json'}
for entry, spec in clients.items():
    files.update('panels/' + path for path in (entry, spec['module'], *spec['assets'].values()))
with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
    for name in sorted(files):
        path = (root / name).resolve()
        path.relative_to(root)
        data = path.read_bytes()
        if legacy and name in ('plugin.json', 'panels/component.json'):
            manifest = json.loads(data)
            manifest['version'] = '1.0.0'
            data = json.dumps(manifest, ensure_ascii=False).encode()
        if legacy and name.endswith('.html'):
            data = data.replace(b'data-schema="2"', b'data-schema="1"')
        info = tarfile.TarInfo(name)
        info.size = len(data)
        archive.addfile(info, io.BytesIO(data))
