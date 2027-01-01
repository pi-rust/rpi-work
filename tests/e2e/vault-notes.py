"""Exercise the local registry, SQLite and desktop cipher with an in-memory keyring."""
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


def check(cli, harness, root):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root), WORK_VAULT_FIXTURE=str(root))
    for key, name in [('HOME', 'home'), ('RPI_WORK_CONFIG_DIR', 'config'),
                      ('RPI_WORK_DATA_DIR', 'data'), ('RPI_CODING_AGENT_DIR', 'agent')]:
        (root / name).mkdir(mode=0o700)
        env[key] = str(root / name)
    example = Path(__file__).resolve().parents[2] / 'examples/work-plugin-vault-notes'
    archive = root / 'notes.tar'
    with tarfile.open(archive, 'w', format=tarfile.USTAR_FORMAT) as tar:
        for name in ['plugin.json', 'panels/component.json', 'panels/notes.html']:
            data = (example / name).read_bytes()
            if name == 'plugin.json':
                # Only the temporary fixture targets this development build.
                manifest = json.loads(data)
                manifest['engines']['work'] = '*'
                data = json.dumps(manifest).encode()
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    args = [cli, 'install', archive, '--grant-panel', 'desktop.vault.get',
            '--grant-panel', 'desktop.vault.set']
    assert subprocess.run(args, cwd=root, env=env, timeout=20, capture_output=True).returncode > 0
    subprocess.run([*args, '--grant-panel', 'desktop.vault.clear'], cwd=root, env=env,
                   check=True, timeout=20)
    result = subprocess.run([harness, '--ignored', 'live_vault_registration', '--nocapture'],
                            cwd=root, env=env, check=True, timeout=30, stdout=subprocess.PIPE, text=True)
    assert '1 passed; 0 failed' in result.stdout
    print(result.stdout)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as base:
        check(*(Path(name).resolve(strict=True) for name in sys.argv[1:]), Path(base).resolve())
