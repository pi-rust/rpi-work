"""Bundle protocol 1 scopes and the app as one offline module in a deterministic USTAR."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
sdk = base.parents[1] / 'crates/foundation/work-plugin-api/sdk'
# Include the entire client, scopes and handshake. Omit unrelated streaming and worker helpers.
client, marker, _ = (sdk / 'work.mjs').read_bytes().partition(b'export async function* streamText(')
runtime = (sdk / 'app-runtime.mjs').read_bytes()
imports = b"import {createWorkspace, workspaceLimits} from './workspace.mjs';\n"
if not marker or b'rpi-component-ready' not in client or not runtime.startswith(imports):
    raise ValueError('review SDK bundle boundaries')
code = b'\n'.join((client, (sdk / 'workspace.mjs').read_bytes(), runtime[len(imports):],
                   (base / 'panel.mjs').read_bytes()))
if b'</script' in code.lower():
    raise ValueError('unsafe inline module')
with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
    for name in ('plugin.json', 'panels/component.json', 'panels/atlas.html'):
        data = (base / name).read_bytes()
        if name.endswith('.html'):
            data += b'<script type="module">' + code + b'</script>'
            if len(data) > 64 * 1024:
                raise ValueError('panel exceeds 64 KiB')
        entry = tarfile.TarInfo(name)
        entry.size = len(data)
        archive.addfile(entry, BytesIO(data))
