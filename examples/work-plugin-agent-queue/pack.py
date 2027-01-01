"""Emit a self-contained USTAR with the local SDK embedded at build time."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile


ROOT = Path(__file__).resolve().parent
SDK = ROOT.parents[1] / 'crates/foundation/work-plugin-api/sdk/agents.mjs'
MARKER = b'// @include agents.mjs'


def panel():
    source = (ROOT / 'panels/queue.html').read_bytes()
    module = SDK.read_bytes()
    if source.count(MARKER) != 1 or b'</script' in module.lower():
        raise ValueError('Invalid inline module')
    document = source.replace(MARKER, module)
    if len(document) > 64 * 1024:
        raise ValueError('Panel exceeds the host limit')
    return document


if __name__ == '__main__':
    files = {'plugin.json': (ROOT / 'plugin.json').read_bytes(),
             'panels/component.json': (ROOT / 'panels/component.json').read_bytes(),
             'panels/queue.html': panel()}
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name, data in files.items():
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, BytesIO(data))
