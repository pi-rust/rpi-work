"""Exercise offline kit commands against a private, disposable WorkrPi registry."""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


CLI = Path(sys.argv[1]).resolve(strict=True)


def check(root):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
    for key in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        path = root / key
        path.mkdir(mode=0o700)
        env[key] = str(path)
    config = Path(env['RPI_WORK_CONFIG_DIR'])
    registry = config / 'gpui-plugin-archives-v2.json'
    policy = config / 'gpui-plugin-policy.json'
    kit = root / 'kit.json'
    lock = root / 'kit.lock.json'

    def run(*args, ok=True):
        result = subprocess.run([CLI, *args], env=env, cwd=root, timeout=15, text=True,
                                capture_output=True, stdin=subprocess.DEVNULL)
        assert result.returncode in ((0,) if ok else (1, 2)), (args, result.stdout, result.stderr)
        return result.stdout

    def records():
        rows = json.loads(registry.read_text())['records']
        assert len(rows) == len({r['manifest']['id'] for r in rows})
        return {r['manifest']['id']: r for r in rows}

    def package(name, stage=1, **changes):
        identity = 'kit.' + name
        manifest = dict(schemaVersion=2, id=identity, version='1.0.0', name=name,
                        engines={'work': '*'}, contributions=[dict(type='ui', id='info',
                        slot='home.cards', title=name, text='Offline reference')])
        manifest.update(changes)
        path = root / (name + '.tar')
        with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as tar:
            data = json.dumps(manifest).encode()
            entry = tarfile.TarInfo('plugin.json')
            entry.size = len(data)
            tar.addfile(entry, io.BytesIO(data))
        return dict(id=manifest['id'], version=manifest['version'], stage=stage,
                    archive=path.name, sha256=hashlib.sha256(path.read_bytes()).hexdigest())

    def save(*packages):
        kit.write_text(json.dumps(dict(schemaVersion=1, packages=packages)))

    def inspect(file=kit, ok=True):
        output = run('plugin-kit', 'inspect', file, ok=ok)
        return json.loads(output) if output else None

    first = package('first')
    second = dict(package('second', 2, contributions=[dict(type='settingsPanel', id='help',
                  title='Reference', fields=[dict(label='Mode', text='Offline')])]), requires=[first['id']])
    save(first, second)
    assert inspect()['nextStage'] == 1
    assert not run('list')
    # Exercise an existing grant without opening any panel or starting a worker.
    old = root / 'old.tar'
    identity = dict(id='kit.previous', version='1.0.0')
    manifest = dict(**identity, schemaVersion=2, name='Previous', engines={'work': '*'},
                    contributions=[dict(type='ui', id='lab', slot='inspector.tabs', title='Lab')])
    component = dict(**identity, schemaVersion=1, title='Previous', description='Local panel',
                     panels=[dict(id='lab', title='Lab', slot='inspector.tabs', entry='lab.html', protocol=1)],
                     actions={'take': dict(capability='desktop.takeUiAction', localOnly=True)})
    with tarfile.open(old, 'w', format=tarfile.USTAR_FORMAT) as tar:
        for name, data in [('plugin.json', json.dumps(manifest).encode()),
                           ('panels/component.json', json.dumps(component).encode()),
                           ('panels/lab.html', b'<!doctype html><p>Local</p>')]:
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            tar.addfile(entry, io.BytesIO(data))
    save(dict(**identity, stage=1, archive=old.name, sha256=hashlib.sha256(old.read_bytes()).hexdigest()))
    assert inspect(ok=False)['packages'][0]['issue'] == 'unsupportedContent'
    assert not run('list')
    run('install', old, '--grant-panel', 'desktop.takeUiAction')
    old_record = records()['kit.previous']
    assert old_record['inspector_grants'] == ['desktop.takeUiAction']
    legacy = config / 'gpui-plugins'
    legacy.mkdir()
    (legacy / 'old.json').write_text(json.dumps(dict(schemaVersion=1, id='kit.legacy', name='Legacy',
        contributions=[dict(type='promptTemplate', command='oldkit', label='Old', text='Old')])))
    assert 'kit.legacy\tlegacy manifest' in run('list')
    before = registry.read_bytes()
    for args in [('install', kit, '1'), ('inspect', kit, '--source', 'github'),
                 ('inspect', kit, '--node', 'https://example.org'),
                 ('install', kit, '1', '0'*64, '--grant-panel', 'desktop.takeUiAction')]:
        run('plugin-kit', *args, ok=False)
    for bad in ['../first.tar', 'a/first.tar', str(root / 'first.tar'), 'https://example.org/x.tar',
                'file:first.tar', r'..\first.tar', 'first.tar:stream', 'a'*130 + '.tar']:
        save(dict(first, archive=bad))
        inspect(ok=False)
    for bad in [dict(first, grants=[]), dict(first, version='*'), dict(first, requires=['kit.missing']),
                dict(first, id='kit.other'), dict(first, sha256='a'*64), dict(first, version='1.0.1'),
                dict(first, stage=0), dict(first, stage=2), dict(first, requires=[first['id']])]:
        save(bad)
        inspect(ok=False)
    for rows in [(dict(first, id='pi-rust.review-workbench'), dict(second, id='review-workbench', requires=[])),
                 (first, first), (first, dict(second, stage=1)),
                 (first, dict(second, archive='FIRST.tar')), (first, dict(second, id=first['id']))]:
        save(*rows)
        inspect(ok=False)
    for data in [' ' * 65537, '{"schemaVersion":1,"schemaVersion":1,"packages":[]}',
                 json.dumps([1, [first]]), json.dumps(dict(schemaVersion=1, packages=[first], grants=[]))]:
        kit.write_text(data)
        inspect(ok=False)
    save(first, second)
    for path in ['https://example.org/kit.json', '../kit.json']:
        inspect(path, ok=False)
    if os.name == 'posix':
        (root / 'link.json').symlink_to(kit)
        inspect('link.json', ok=False)
        (root / 'alias').symlink_to(root, target_is_directory=True)
        inspect('alias/kit.json', ok=False)
        (root / 'link.tar').symlink_to(root / 'first.tar')
        save(dict(first, archive='link.tar'))
        inspect(ok=False)
        os.mkfifo(root / 'pipe.tar')
        save(dict(first, archive='pipe.tar'))
        inspect(ok=False)
    with (root / 'large.tar').open('wb') as file:
        file.truncate(33 * 1024 * 1024)
    save(dict(first, archive='large.tar'))
    inspect(ok=False)
    for name in ('../plugin.json', 'link'):
        path = root / 'invalid.tar'
        with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as tar:
            entry = tarfile.TarInfo(name)
            if name == 'link':
                entry.type = tarfile.SYMTYPE
                entry.linkname = '../plugin.json'
            tar.addfile(entry)
        save(dict(first, archive=path.name, sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
        assert inspect(ok=False)['packages'][0]['issue'] == 'invalidOrIncompatibleArchive'
    save(package('incompatible', engines={'work': '>=999.0.0'}))
    assert inspect(ok=False)['packages'][0]['issue'] == 'invalidOrIncompatibleArchive'
    save(*(package('card' + str(i)) for i in range(24)))
    assert inspect(ok=False)['packages'][-1]['issue'] == 'registryCapacity'
    fields = [dict(label='Item', text='x' * 1900) for _ in range(8)]
    sections = [dict(type='settingsPanel', id='section' + str(i), title='Info', fields=fields) for i in range(4)]
    save(*(package('large' + str(i), contributions=sections) for i in range(18)))
    assert inspect(ok=False)['packages'][-1]['issue'] == 'registryCapacity'
    save(package('legacy'), package('overwrite', id='kit.previous', version='2.0.0'),
         package('native', dependencies=[dict(kind='skill', name='test', version='*')]),
         package('prompt', contributions=[dict(type='promptTemplate', id='demo', command='demo',
                                               label='Run', text='Never run this')]))
    denied = inspect(ok=False)['packages']
    assert [p['issue'] for p in denied] == ['legacyConflict', 'installedConflict',
                                             'nativeDependency', 'unsupportedContent'], denied
    assert all(p['suggestion'] for p in denied)
    save(first, second)
    lock.write_bytes(run('plugin-kit', 'lock', kit).encode())
    assert json.loads(lock.read_text()) == json.loads(kit.read_text())
    preview = inspect(lock)
    assert preview['lockSha256'] == hashlib.sha256(lock.read_bytes()).hexdigest()
    token = preview['confirmation']
    run('plugin-kit', 'install', kit, '1', token, ok=False)
    run('plugin-kit', 'install', lock, '2', token, ok=False)
    run('plugin-kit', 'install', lock, '1', '0'*64, ok=False)
    save(first)
    run('plugin-kit', 'install', kit, '1', token, ok=False)
    policy.write_text(json.dumps(dict(schemaVersion=1, expiresAt=4102444800, deny=[first['id']], allow=[])))
    assert inspect(lock, ok=False)['packages'][0]['issue'] == 'hostRejected'
    run('plugin-kit', 'install', lock, '1', token, ok=False)
    policy.write_text('{}')
    run('plugin-kit', 'install', lock, '1', token, ok=False)
    policy.unlink()
    archive = root / second['archive']
    original = archive.read_bytes()
    archive.write_bytes(original + b'changed')
    run('plugin-kit', 'install', lock, '1', token, ok=False)
    archive.write_bytes(original)
    assert registry.read_bytes() == before
    result = json.loads(run('plugin-kit', 'install', lock, '1', token))
    assert [p['state'] for p in result['packages']] == ['installed', 'deferred']
    assert result['lockSha256'] == preview['lockSha256']
    assert (config / 'gpui-plugin-tars' / (first['sha256'] + '.tar')).read_bytes() == (root / first['archive']).read_bytes()
    assert records()[first['id']]['sha256'] == first['sha256'] and second['id'] not in records()
    current = registry.read_bytes()
    disabled = json.loads(current)
    next(r for r in disabled['records'] if r['manifest']['id'] == first['id'])['enabled'] = False
    registry.write_text(json.dumps(disabled))
    assert inspect(lock, ok=False)['packages'][0]['issue'] == 'installedConflict'
    assert not records()[first['id']]['enabled']
    registry.write_bytes(current)
    stage2 = inspect(lock)
    assert stage2['nextStage'] == 2 and stage2['confirmation'] != token
    run('plugin-kit', 'install', lock, '2', token, ok=False)
    run('remove', first['id'])
    run('plugin-kit', 'install', lock, '2', stage2['confirmation'], ok=False)
    run('plugin-kit', 'install', lock, '1', token, ok=False)
    run('plugin-kit', 'install', lock, '1', inspect(lock)['confirmation'])
    run('plugin-kit', 'install', lock, '2', stage2['confirmation'], ok=False)
    run('plugin-kit', 'install', lock, '2', inspect(lock)['confirmation'])
    assert inspect(lock)['nextStage'] is None
    assert all(p['state'] == 'unchanged' for p in inspect(lock)['packages'])
    assert not records()[second['id']].get('inspector_grants')
    # A directory at the second archive destination forces a real commit failure.
    a, b, c = (package(name) for name in ['a', 'b', 'c'])
    save(a, b, c)
    obstacle = config / 'gpui-plugin-tars' / (b['sha256'] + '.tar')
    obstacle.mkdir()
    token = inspect()['confirmation']
    result = json.loads(run('plugin-kit', 'install', kit, '1', token, ok=False))
    assert [p['state'] for p in result['packages']] == ['installed', 'failed', 'notAttempted'], result
    assert a['id'] in records() and b['id'] not in records() and c['id'] not in records()
    obstacle.rmdir()
    run('plugin-kit', 'install', kit, '1', token, ok=False)
    result = json.loads(run('plugin-kit', 'install', kit, '1', inspect()['confirmation']))
    assert [p['state'] for p in result['packages']] == ['unchanged', 'installed', 'installed']
    assert records()['kit.previous'] == old_record and 'kit.legacy\tlegacy manifest' in run('list')
    print('Offline kit validation, staged consent, host registration, recovery and legacy isolation passed')


with tempfile.TemporaryDirectory() as folder:
    check(Path(folder).resolve())
