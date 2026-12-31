"""Exercise a real private registry, editor selection, review, undo and revocation."""
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


def main(cli, tests):
    example = Path(__file__).resolve().parents[2] / 'examples/work-plugin-editor-services'
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder).resolve()
        env = dict(RUST_BACKTRACE='1', PATH=os.environ['PATH'], TMPDIR=str(root), WORK_EDITOR_FIXTURE=str(root))
        for key, name in [('HOME', 'home'), ('RPI_WORK_CONFIG_DIR', 'config'),
                          ('RPI_WORK_DATA_DIR', 'data'), ('RPI_CODING_AGENT_DIR', 'agent')]:
            (root / name).mkdir(mode=0o700)
            env[key] = str(root / name)
        # The installed example requires the next release. Only this fixture
        # targets the current development build that contains the same API.
        archive = root / 'editor.tar'
        with tarfile.open(archive, 'w', format=tarfile.USTAR_FORMAT) as tar:
            for name in ['plugin.json', 'panels/component.json', 'panels/editor.html']:
                data = (example / name).read_bytes()
                if name == 'plugin.json':
                    manifest = json.loads(data)
                    manifest['engines']['work'] = '*'
                    data = json.dumps(manifest).encode()
                info = tarfile.TarInfo(name)
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
        subprocess.run([cli, 'install', str(archive), '--grant-panel', 'desktop.takeUiAction',
                        '--grant-panel', 'desktop.offerEditorServices'], env=env, cwd=root,
                       check=True, timeout=25)
        result = subprocess.run([tests, '--ignored', 'live_editor_service_review', '--nocapture'],
                                cwd=root, env=env, text=True, stdout=subprocess.PIPE, timeout=30)
        print(result.stdout)
        assert result.returncode == 0 and '1 passed; 0 failed' in result.stdout
        assert not (root / 'fixture.rs').exists()


if __name__ == '__main__':
    main(*sys.argv[1:])
