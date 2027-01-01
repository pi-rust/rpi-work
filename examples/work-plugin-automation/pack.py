"""Stream one deterministic USTAR with the local workflow module embedded."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
sdk = base.parents[1] / 'crates/foundation/work-plugin-api/sdk/workflow.mjs'
code = sdk.read_bytes() + b'\n' + (base / 'panel.mjs').read_bytes()
if b'</script' in code.lower():
    raise ValueError('unsafe inline module')
with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
    for name in ('plugin.json', 'panels/component.json', 'panels/automation.html'):
        data = (base / name).read_bytes()
        if name.endswith('.html'):
            data += b'<script type="module">' + code + b'</script>'
            if len(data) > 64 * 1024:
                raise ValueError('panel exceeds 64 KiB')
        entry = tarfile.TarInfo(name)
        entry.size = len(data)
        archive.addfile(entry, BytesIO(data))
