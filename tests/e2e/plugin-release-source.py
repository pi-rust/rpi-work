"""Exercise the actual local CLI without using a network or a real registry."""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


def row(root, version):
    manifest = dict(schemaVersion=2, id='example.source', name='Source fixture',
                    version=version, engines=dict(work='*'), contributions=[
                        dict(type='ui', id='card', title='Fixture', slot='home.cards')])
    filename = root / f'example.source-{version}.tar'
    with tarfile.open(filename, 'w', format=tarfile.USTAR_FORMAT) as archive:
        data = json.dumps(manifest).encode()
        info = tarfile.TarInfo('plugin.json')
        info.size = len(data)
        archive.addfile(info, io.BytesIO(data))
    raw = filename.read_bytes()
    return dict(id=manifest['id'], version=version, size=len(raw),
                sha256=hashlib.sha256(raw).hexdigest(), tags=['test'])


def main(binary):
    cli = Path(binary).resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
        for k in ['HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_CODING_AGENT_DIR', 'RPI_WORK_DATA_DIR']:
            path = root / k
            path.mkdir(mode=0o700)
            env[k] = str(path)

        def run(*args, ok=True):
            result = subprocess.run([cli, *args], cwd=root, env=env, capture_output=True,
                                    text=True, check=False, timeout=15)
            assert (result.returncode == 0) == ok, (args, result.stderr)
            return result.stdout

        index = root / 'plugin-index.json'
        one = row(root, '1.0.0')
        beta = row(root, '3.0.0-rc.1')
        two = row(root, '2.0.0')
        index.write_text(json.dumps(dict(schemaVersion=2, plugins=[one, beta])))
        assert run('search', '--source', str(root)).strip() == 'example.source\t1.0.0'
        run('install', 'example.source', '--source', str(index))
        listing = run('list')
        assert '1.0.0' in listing and str(root) not in listing
        index.write_text(json.dumps(dict(schemaVersion=2, plugins=[one, beta, two])))
        run('update', 'example.source', ok=False)  # No matching desktop preference.
        run('update', 'example.source', '--source', str(root))
        assert '2.0.0' in run('list')
        bad = row(root, '2.1.0')
        bad['sha256'] = '0' * 64
        index.write_text(json.dumps(dict(schemaVersion=2, plugins=[bad])))
        run('update', 'example.source', '--source', str(root), ok=False)
        assert '2.0.0' in run('list')
        print('V2 discovery, stable selection, exact-source update and tamper refusal passed')


if __name__ == '__main__':
    main(*sys.argv[1:])
