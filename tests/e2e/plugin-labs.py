"""Install the unchanged SDK TARs alongside a legacy panel in a temporary registry.

Pass a CLI built for the target desktop version and a folder containing the five
SDK archives named after their example directories without the work-plugin- prefix.
No panels, agents, native resources or background workers are started.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


EXAMPLES = Path(__file__).resolve().parents[2] / 'examples'
CAPABILITIES = {
    'rich-panel': [],
    'editor-services': ['desktop.takeUiAction', 'desktop.offerEditorServices'],
    'model-lab': ['desktop.takeUiAction'],
    'knowledge-lab': ['desktop.storage.get', 'desktop.storage.set', 'desktop.offerContext'],
    'agent-lab': ['desktop.openProjectSession'],
    'tool-lab': ['desktop.sessions.open', 'desktop.sessions.release', 'desktop.tools.list',
                 'desktop.tools.call', 'desktop.tools.status'],
}


def check(cli, archives, root):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
    for name in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        path = root / name
        path.mkdir(mode=0o700)
        env[name] = str(path)

    def run(*args, accepted=True):
        result = subprocess.run([cli, *args], env=env, cwd=root, capture_output=True,
                                timeout=30, text=True, stdin=subprocess.DEVNULL)
        assert (result.returncode == 0) == accepted and result.returncode >= 0, result.stderr
        return result.stdout

    def records():
        path = Path(env['RPI_WORK_CONFIG_DIR']) / 'gpui-plugin-archives-v2.json'
        rows = json.loads(path.read_text())['records']
        assert len(rows) == len(set(r['manifest']['id'] for r in rows))
        return {r['manifest']['id']: r for r in rows}

    expected = {}
    assert not run('list')
    for name, grants in CAPABILITIES.items():
        example = EXAMPLES / ('work-plugin-' + name)
        source = archives / (name + '.tar')
        if name == 'rich-panel':
            source = root / 'old.tar'
            with tarfile.open(source, 'w', format=tarfile.USTAR_FORMAT) as tar:
                for path in ('plugin.json', 'panels/component.json', 'panels/guide.html'):
                    tar.add(example / path, arcname=path)
        manifest = json.loads((example / 'plugin.json').read_text())
        identity = manifest['id']
        with tarfile.open(source, 'r:') as tar:
            assert json.load(tar.extractfile('plugin.json')) == manifest
        if grants:
            run('install', source, accepted=False)
            assert records() == expected
        args = [arg for grant in grants for arg in ('--grant-panel', grant)]
        run('install', source, *args)
        record = records()[identity]
        assert record['enabled'] and record['sha256'] == hashlib.sha256(source.read_bytes()).hexdigest()
        assert sorted(record.get('inspector_grants', [])) == sorted(grants)
        expected[identity] = record
        assert records() == expected
        print('Verified', identity, len(grants), 'grants')
    assert set(line.split('\t')[0] for line in run('list').splitlines()) == set(expected)
    for identity in reversed(list(expected)):
        run('remove', identity)
        del expected[identity]
        assert records() == expected
    assert not run('list')
    print('Installation, missing grants, archive identity and independent removal passed')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as folder:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(folder).resolve())
