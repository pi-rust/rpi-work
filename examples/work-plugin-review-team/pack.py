"""Emit the two manifests and a self-contained panel as USTAR on stdout."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile


ROOT = Path(__file__).resolve().parent
SDK = ROOT.parents[1] / 'crates/foundation/work-plugin-api/sdk/agents.mjs'


def panel():
    source = (ROOT / 'panels/review.html').read_bytes()
    for path in (SDK, ROOT / 'panels/rules.mjs'):
        marker = f'// @include {path.name}'.encode()
        module = path.read_bytes()
        if source.count(marker) != 1 or b'</script' in module.lower():
            raise ValueError('Invalid inline module')
        source = source.replace(marker, module)
    if len(source) > 64 * 1024:
        raise ValueError('Panel exceeds the host limit')
    return source


if __name__ == '__main__':
    files = {'plugin.json': (ROOT / 'plugin.json').read_bytes(),
             'panels/component.json': (ROOT / 'panels/component.json').read_bytes(),
             'panels/review.html': panel()}
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name, data in files.items():
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, BytesIO(data))
