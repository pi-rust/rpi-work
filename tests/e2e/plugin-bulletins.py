"""Offline CLI regression. Run with python3 tests/e2e/plugin-bulletins.py <rpi-work>."""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import time


ID = 'example.bulletins'
COMMAND = 'plugin-bulletins'
PROFILE = 'plugin-publisher'


def fixture(root, env):
    manifest = dict(schemaVersion=2, id=ID, version='1.0.0', name='Bulletins',
                    engines={'work': '*'}, contributions=[dict(type='ui', id='info',
                    slot='home.cards', title='News', text='Offline')])
    path = root / f'{ID}-1.0.0.tar'
    with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as archive:
        data = json.dumps(manifest).encode()
        entry = tarfile.TarInfo('plugin.json')
        entry.size = len(data)
        archive.addfile(entry, io.BytesIO(data))
    row = dict(id=ID, version='1.0.0', sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
               size=path.stat().st_size, author='Example developer', review={'advisory': 'Update now'})
    # Generate independent ephemeral keys. Only public policy fields leave the child process.
    def policy(source, expiry):
        script = r'''
        const crypto = require('node:crypto');
        const [id, version, digest, expires] = process.argv.slice(1);
        const key = () => crypto.generateKeyPairSync('ed25519');
        const pub = pair => Buffer.from(pair.publicKey.export({format:'jwk'}).x, 'base64url').toString('base64');
        const sign = (pair, text) => crypto.sign(null, Buffer.from(text), pair.privateKey).toString('base64');
        const root = key(), signer = key(), publicKey = pub(signer);
        const binding = sign(root, `workrpi-plugin-publisher-v2\n${id}\n${publicKey}\n${expires}\n`);
        const signature = sign(signer, `workrpi-plugin-v1\n${id}\n${version}\n${digest}\n`);
        process.stdout.write(JSON.stringify({rootKey:pub(root),publicKey,binding,signature}));
        '''
        output = subprocess.run(['node', '-e', script, ID, row['version'], row['sha256'], str(expiry)],
                                env=env, cwd=root, timeout=15, capture_output=True, check=True,
                                stdin=subprocess.DEVNULL)
        keys = json.loads(output.stdout)
        publisher = dict(id=ID, rootKey=keys['rootKey'], publicKey=keys['publicKey'], signature=keys['binding'])
        release = dict(id=ID, version=row['version'], versions='^1.0.0', source=source,
                       sha256=row['sha256'], publicKey=keys['publicKey'], signature=keys['signature'])
        return dict(schemaVersion=2, expiresAt=expiry, allow=[release], deny=[],
                    publishers=[publisher], denyVersions=[])
    return row, policy


def check(root, cli):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
    for key in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        path = root / key
        path.mkdir(mode=0o700)
        env[key] = str(path)
    config = Path(env['RPI_WORK_CONFIG_DIR'])
    registry = config / 'gpui-plugin-archives-v2.json'
    policy = config / 'gpui-plugin-policy.json'
    saved = config / f'gpui-plugin-bulletins-v1-{ID}.json'
    index = root / 'plugin-index.json'
    row, generate = fixture(root, env)

    def run(*args, error=None):
        result = subprocess.run([cli, *args], env=env, cwd=root, timeout=15, text=True,
                                capture_output=True, stdin=subprocess.DEVNULL)
        if error is None:
            assert result.returncode == 0, (args, result.stderr)
            return json.loads(result.stdout) if args[0] in (COMMAND, PROFILE) else result.stdout
        assert result.returncode in (1, 2) and not result.stdout, (args, result.returncode, result.stdout)
        assert error in result.stderr, (args, result.stderr)

    def publish(**changes):
        index.write_text(json.dumps(dict(schemaVersion=2, plugins=[dict(row, **changes)])))

    def bulletin(op, *args, **kwargs):
        return run(COMMAND, op, ID, *args, **kwargs)

    publish()
    run('install', ID, '--source', root)
    before = registry.read_bytes()
    source = json.loads(before)['records'][0]['source']
    assert source.startswith('local:')
    assert bulletin('status') == dict(id=ID, subscribed=False, active=False)
    assert not saved.exists()
    bulletin('refresh', root, error='subscription_required')
    bulletin('subscribe', error='policy_v2_required')
    assert run(PROFILE, ID)['policyV2'] is None
    assert run(PROFILE, ID, root)['identity'] == 'unverified'
    assert run(PROFILE, ID, root)['author'] == row['author']
    expires = int(time.time()) + 3600
    valid = generate(source, expires)
    legacy = {k: valid[k] for k in ('expiresAt', 'deny', 'allow')}
    policy.write_text(json.dumps(dict(legacy, schemaVersion=1)))
    assert run(PROFILE, ID)['policyV2'] is None
    bulletin('subscribe', error='policy_v2_required')
    policy.write_text(json.dumps(valid))
    original = policy.read_bytes()
    for args in [(COMMAND, 'subscribe', '../bad'), (COMMAND, 'subscribe', ID, '--source', 'github'),
                 (COMMAND, 'subscribe', ID, '--node', 'https://example.invalid'),
                 (COMMAND, 'subscribe', ID, '--grant-panel', 'desktop.takeUiAction'),
                 (PROFILE, ID, 'https://example.invalid'), (PROFILE, ID, 'relative'),
                 (PROFILE, 'bulletins'), (PROFILE, ID, '--source', 'cdn')]:
        run(*args, error='')
    assert not saved.exists()
    profile = run(PROFILE, ID, root)
    assert profile['identity'] == 'unverified' and profile['author'] == row['author']
    assert profile['registeredSha256'] == row['sha256']
    assert profile['policyV2'] == {**{k: valid['publishers'][0][k] for k in ('rootKey', 'publicKey')},
                                   'expiresAt': expires}
    assert run(PROFILE, ID)['author'] is None
    assert bulletin('subscribe')['subscribed']
    pin = saved.read_bytes()
    assert str(root).encode() not in pin and b'Update now' not in pin
    bulletin('subscribe', error='unsubscribe_first')
    assert bulletin('status')['active']
    notice = bulletin('refresh', root)
    assert notice['verification'] == 'unverified' and notice['advisory'] == 'Update now'
    assert not notice['withdrawn']
    text = '$(touch EXECUTED) [read](file:///example) <script>test()</script>'
    publish(review=dict(advisory=text, withdrawn=True), author='Unverified')
    notice = bulletin('refresh', root)
    assert notice['withdrawn'] and notice['advisory'] == text and not (root / 'EXECUTED').exists()
    assert run(PROFILE, ID, root)['identity'] == 'unverified'
    assert 'advisory' not in run(PROFILE, ID, root)
    other = root / 'copy'
    other.mkdir()
    (other / index.name).write_bytes(index.read_bytes())
    for path in [other, 'https://example.invalid', '../index', root / '..']:
        bulletin('refresh', path, error='original_local_directory_required')
    for changes in [dict(sha256='0'*64), dict(version='2.0.0'), dict(id='other.plugin'),
                    dict(author='bad\u202ename'), dict(publisher='official'), dict(review={'advisory': 'a'*1025}),
                    dict(review={'advisory': 'bad\x1b[2J'}), dict(review={'grant': True})]:
        publish(**changes)
        bulletin('refresh', root, error='release_unavailable')
        run(PROFILE, ID, root, error='release_unavailable')
    if os.name == 'posix':
        index.unlink()
        index.symlink_to(other / index.name)
        bulletin('refresh', root, error='release_unavailable')
        index.unlink()
        os.mkfifo(index)
        bulletin('refresh', root, error='release_unavailable')
        index.unlink()
    publish(review={})
    assert bulletin('refresh', root)['advisory'] is None
    assert saved.read_bytes() == pin and registry.read_bytes() == before and policy.read_bytes() == original
    for rejected, error in [(generate(source, 1), 'plugin_policy_expired'),
                            (dict(valid, deny=[ID]), 'plugin_policy_denied'),
                            (dict(valid, denyVersions=[{'id': ID, 'from': '1.0.0', 'until': '1.1.0'}]),
                             'plugin_policy_version'),
                            (dict(valid, allow=[dict(valid['allow'][0], source='direct')]), 'plugin_policy_source'),
                            (dict(valid, expiresAt=expires+1), 'plugin_policy_signature'),
                            (dict(valid, trust=True), 'plugin_policy_invalid')]:
        policy.write_text(json.dumps(rejected))
        bulletin('refresh', root, error=error)
        assert not bulletin('status')['active']
        run(PROFILE, ID, error=error)
    policy.unlink()
    bulletin('refresh', root, error='policy_v2_required')
    policy.write_text(json.dumps(generate(source, expires)))
    bulletin('refresh', root, error='subscription_stale')
    assert not bulletin('unsubscribe')['subscribed'] and not saved.exists()
    bulletin('refresh', root, error='subscription_required')
    if os.name == 'posix':
        saved.symlink_to(policy)
        bulletin('unsubscribe', error='settings_invalid')
        bulletin('refresh', root, error='settings_invalid')
        saved.unlink()
    saved.write_text('[]')
    bulletin('refresh', root, error='settings_invalid')
    bulletin('unsubscribe')
    policy.write_bytes(original)
    bulletin('subscribe')
    run('remove', ID)
    bulletin('refresh', root, error='registration_unavailable')
    run('install', ID, '--source', root)
    bulletin('refresh', root, error='subscription_stale')
    policy.write_text(json.dumps(dict(valid, deny=[ID])))
    bulletin('unsubscribe')
    bulletin('subscribe', error='plugin_policy_denied')
    assert not saved.exists() and not (root / 'EXECUTED').exists()
    print('Offline subscription, rotation, expiry, denial, reinstall and unverified publisher passed')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as folder:
        check(Path(folder).resolve(), Path(sys.argv[1]).resolve(strict=True))
