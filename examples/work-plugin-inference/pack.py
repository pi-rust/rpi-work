"""Write a standalone deterministic USTAR to stdout. No dependencies or network."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
sdk = base.parents[1] / 'crates/foundation/work-plugin-api/sdk'
imports = b"import {streamText} from './work.mjs';\n"
module = (sdk / 'inference.mjs').read_bytes()
if not module.startswith(imports):
    raise ValueError('review inference imports')
code = b'\n'.join(((sdk / 'work.mjs').read_bytes(), module[len(imports):],
                   (base / 'panel.mjs').read_bytes()))
if b'</script' in code.lower():
    raise ValueError('unsafe inline module')
with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
    for name in ('plugin.json', 'panels/component.json', 'panels/inference.html'):
        data = (base / name).read_bytes()
        if name.endswith('.html'):
            data += b'<script type="module">' + code + b'</script>'
            if len(data) > 64 * 1024:
                raise ValueError('panel exceeds 64 KiB')
        entry = tarfile.TarInfo(name)
        entry.size = len(data)
        archive.addfile(entry, BytesIO(data))
