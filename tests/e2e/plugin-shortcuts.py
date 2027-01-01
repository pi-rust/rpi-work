"""Install an inert shortcut in an isolated profile and test the native preferences UI."""
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

cli, harness = (Path(name).resolve(strict=True) for name in sys.argv[1:])
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder).resolve()
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
    for key in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    manifest = dict(schemaVersion=2, id='example.shortcuts', name='Shortcuts', version='1.0.0',
                    engines={'work': '*'}, contributions=[
                        dict(type='ui', slot='command.shortcuts', scope='device', id='open',
                             title='mod-shift-j', action={'type': 'openPanel', 'target': 'panel'}),
                        dict(type='ui', slot='workspace.bottom.panels', scope='device', id='panel',
                             title='Preview')])
    path = root / 'shortcut.tar'
    with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as archive:
        data = json.dumps(manifest).encode()
        entry = tarfile.TarInfo('plugin.json')
        entry.size = len(data)
        archive.addfile(entry, io.BytesIO(data))
    subprocess.run([cli, 'install', path], cwd=root, env=env, check=True, timeout=20)
    result = subprocess.run([harness, '--ignored', 'live_plugin_shortcut_settings', '--nocapture'],
                            cwd=root, env=env, check=True, timeout=30, text=True, stdout=subprocess.PIPE)
    print(result.stdout)
    assert '1 passed; 0 failed' in result.stdout
