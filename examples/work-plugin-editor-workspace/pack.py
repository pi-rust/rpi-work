"""Bundle the protocol 1 client, workspace and scratch editor as a deterministic USTAR."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile


BASE = Path(__file__).resolve().parent
SDK = BASE.parents[1] / 'crates/foundation/work-plugin-api/sdk'


def bundle():
    # Use the existing client and handshake. Leave streams and worker helpers out.
    client, marker, _ = (SDK / 'work.mjs').read_bytes().partition(b'export async function* streamText(')
    editor = (SDK / 'editor-workspace.mjs').read_bytes()
    imports = b"import {createWorkspace, workspaceLimits} from './workspace.mjs';\n"
    if not marker or b'rpi-component-ready' not in client or not editor.startswith(imports):
        raise ValueError('review SDK bundle boundaries')
    code = b'\n'.join((client, (SDK / 'workspace.mjs').read_bytes(), editor[len(imports):],
                       (BASE / 'panel.mjs').read_bytes()))
    if b'</script' in code.lower():
        raise ValueError('unsafe inline module')
    html = (BASE / 'panels/scratch.html').read_bytes() + b'<script type="module">' + code + b'</script>'
    if len(html) > 64 * 1024:
        raise ValueError('panel exceeds 64 KiB')
    return html


if __name__ == '__main__':
    panel = bundle()
    with tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.USTAR_FORMAT) as archive:
        for name in ('plugin.json', 'panels/component.json', 'panels/scratch.html'):
            data = panel if name.endswith('.html') else (BASE / name).read_bytes()
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, BytesIO(data))
