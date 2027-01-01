"""Inspect an interrupted write and archive only the reviewed local receipt."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check(binary, runtime, root):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root), RPI_WORK_RPI_BIN=str(runtime))
    for key, name in [('HOME', 'home'), ('RPI_WORK_CONFIG_DIR', 'config'),
                      ('RPI_WORK_DATA_DIR', 'data'), ('RPI_CODING_AGENT_DIR', 'agent'),
                      ('RPI_WORK_HOME', 'work')]:
        (root / name).mkdir(mode=0o700)
        env[key] = str(root / name)

    def run(*args, ok=True):
        result = subprocess.run([binary, 'plugin-transactions', *args], cwd=root, env=env,
                                capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL)
        assert result.returncode >= 0 and (result.returncode == 0) == ok, (args[0], result.stderr)
        if ok:
            return json.loads(result.stdout)

    assert run('list') == {'receipts': [], 'rejected': 0}
    directory = root / 'data/artifacts/plugin-transactions'
    directory.mkdir(exist_ok=True, parents=True)
    receipt = directory / 'install-x9C8fg'
    header = dict(schema=1, archive='a' * 64, plan=[dict(action='install', target='b' * 64)])
    receipt.write_text(json.dumps(header) + '\n' + json.dumps(dict(index=0, state='pending')) + '\n')
    receipt.chmod(0o600)
    invalid = directory / 'install-x9C8fh'
    invalid.write_text('{')
    result = run('list')
    assert result['rejected'] == 1 and [r['id'] for r in result['receipts']] == [receipt.name], result
    run('inspect', '../' + receipt.name, ok=False)
    run('list', '--url', 'https://example.invalid', ok=False)
    review = run('inspect', receipt.name)['review']
    assert review['next'] == 'resolve_unknown_write' and not review.get('registrationCheck')
    token = review['archiveConfirmation']
    original = receipt.read_bytes()
    run('archive', receipt.name, '0' * 64, ok=False)
    assert receipt.read_bytes() == original
    receipt.write_bytes(original.replace(b'"schema": 1', b'"schema":1'))
    changed = receipt.read_bytes()
    assert original != changed
    run('archive', receipt.name, token, ok=False)
    assert receipt.read_bytes() == changed
    current = run('inspect', receipt.name)['review']['archiveConfirmation']
    assert current != token
    assert run('archive', receipt.name, current) == {'archived': receipt.name}
    assert not receipt.exists() and invalid.read_text() == '{'
    [archived] = (directory / 'reviewed').glob('*/' + receipt.name)
    assert archived.read_bytes() == changed
    assert run('list') == {'receipts': [], 'rejected': 1}
    print('Local transaction CLI, malformed input, stale confirmation and retained evidence passed')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as temp:
        check(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(strict=True), Path(temp).resolve())
