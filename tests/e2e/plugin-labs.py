"""Install the unchanged SDK TARs alongside a legacy panel in a temporary registry.

Pass a CLI built for the target desktop version and a folder containing the five
SDK archives named after their example directories without the work-plugin- prefix.
Add --round8 to include vault-notes, agent-graph, agent-team, debug-lab, document-lab, symbol-lab and local-index from the same folder.
Add --round9 for board, message-cards, automation, agent-queue, schedule, review-team, signals, brief, vector-lab, retrospective and image-notes.
No panels, agents, native resources or background workers are started.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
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


ROUND8 = {
    'vault-notes': ['desktop.vault.get', 'desktop.vault.set', 'desktop.vault.clear'],
    'document-lab': ['desktop.takeUiAction'],
    'symbol-lab': ['desktop.takeUiAction', 'desktop.observeWorkspace', 'desktop.offerEditorServices'],
    'debug-lab': [],
    'agent-team': ['desktop.models.capabilities', 'desktop.models.stream', 'desktop.models.read', 'desktop.models.cancel'],
    'agent-graph': ['desktop.vault.get', 'desktop.vault.set'],
    'local-index': ['desktop.vault.get', 'desktop.vault.set', 'desktop.vault.clear', 'desktop.offerContext'],
}


ROUND9 = {
    'board': ['desktop.data.get', 'desktop.data.commit'],
    'message-cards': [],
    'automation': ['desktop.events.files', 'desktop.events.unsubscribe', 'desktop.notify'],
    'agent-queue': [],
    'schedule': [],
    'review-team': [],
    'signals': ['desktop.observeLifecycle'],
    'brief': [],
    'vector-lab': [],
    'retrospective': [],
    'image-notes': ['desktop.takeUiAction', 'desktop.readUiAttachment'],
}


def check(cli, archives, root, capabilities):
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
    for name, grants in capabilities.items():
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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('archives', type=Path)
    parser.add_argument('--round8', action='store_true')
    parser.add_argument('--round9', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        check(args.cli.resolve(), args.archives.resolve(), Path(folder).resolve(),
              {**CAPABILITIES, **(ROUND8 if args.round8 else {}), **(ROUND9 if args.round9 else {})})
