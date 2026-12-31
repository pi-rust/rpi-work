"""Check the real local owner and registry across isolated CLI invocations."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def main(binary, runtime):
    cli = Path(binary).resolve(strict=True)
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary).resolve()
        for name in ('home', 'agent', 'work', 'config', 'data'):
            (root / name).mkdir()
        env = dict(PATH=os.environ['PATH'], HOME=str(root / 'home'), TMPDIR=str(root),
                   RPI_CODING_AGENT_DIR=str(root / 'agent'), RPI_WORK_HOME=str(root / 'work'),
                   RPI_WORK_CONFIG_DIR=str(root / 'config'), RPI_WORK_DATA_DIR=str(root / 'data'),
                   RPI_WORK_RPI_BIN=str(Path(runtime).resolve(strict=True)))
        def run(*args, ok=True):
            result = subprocess.run([cli, *args], cwd=root, env=env, text=True,
                                    capture_output=True, timeout=30, check=False)
            assert (result.returncode == 0) == ok, (args, result.stderr)
            return result.stdout

        path = root / 'mobile.json'
        items = [dict(id='info', slot='mobile.workspace.cards', title='Info', operation='health'),
                 dict(id='note', slot='mobile.composer.context.items', title='Note', operation='context', text='Demo')]
        install = ['mobile-install', 'example.mobile', '1.0.0', path.name, '--allow']
        path.write_text(json.dumps(dict(schemaVersion=1, items=items, script='denied')))
        run(*install, 'info', ok=False)
        path.write_text(json.dumps(dict(schemaVersion=1, items=items)))
        run(*install, 'unknown', ok=False)
        assert not json.loads(run('mobile-list'))['items']
        digest = run(*install, 'info').strip().split('\t')[-1]
        run(*install, 'note', ok=False)
        run('mobile-remove', 'example.mobile', '0'*64, ok=False)
        [item] = json.loads(run('mobile-list'))['items']
        assert item['id'] == 'info' and item['sha256'] == digest
        run('mobile-remove', 'example.mobile', digest)
        assert not json.loads(run('mobile-list'))['items']
        run(*install, 'note')
        [new] = json.loads(run('mobile-list'))['items']
        assert new['id'] == 'note' and new['generation'] != item['generation']
        print('Local mobile installation, selective grant, pinned removal and reinstallation passed')


if __name__ == '__main__':
    main(*sys.argv[1:])
