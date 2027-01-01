"""Offline plugin acceptance for a trusted local rpi-work binary. Emit JSON on stdout."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile
import tempfile


PLATFORMS = ('Darwin', 'Linux', 'Windows')
SDK = Path(__file__).resolve().parents[2] / 'crates/foundation/work-plugin-api/sdk'
UI_CASES = ('outlets_follow_registration_and_preference_snapshots',
            'all_outlets_mount_and_only_host_confirmation_edits',
            'stale_or_unprivileged_offers_never_append')
OLD = 'platform.old'
PANEL = 'platform.panel'
CAPABILITY = 'desktop.takeUiAction'
GRANT = ('--grant-panel', CAPABILITY)


class Failure(Exception):
    """Only fixed diagnostic labels are included in reports."""


def require(condition, message):
    if not condition:
        raise Failure(message)


def environment(root):
    root.mkdir(mode=0o700)
    env = {'PATH': os.defpath}
    if os.name == 'nt':
        system = os.environ['SystemRoot']
        env.update(SystemRoot=system, WINDIR=system, PATH=str(Path(system) / 'System32'))
    for keys in ('HOME USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'TMPDIR TEMP TMP',
                 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME',
                 'RPI_WORK_HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        path = root / keys.split()[0]
        path.mkdir(mode=0o700)
        for key in keys.split():
            env[key] = str(path)
    return env


def execute(binary, args, cwd, env, expected=0, timeout=30):
    result = subprocess.run([binary, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=timeout)
    require(result.returncode == expected, f'expected exit {expected}, got {result.returncode}')
    if expected:
        require(result.stderr.strip(), 'missing rejection diagnostic')
    return result.stdout.decode('utf-8')


def package(path, plugin, version, extra='other.html', engine='*'):
    identity = dict(id=plugin, version=version)
    manifest = dict(**identity, name='Platform', engines={'work': engine})
    files = {}
    if plugin == OLD:
        manifest.update(schemaVersion=1, contributions=[dict(type='promptTemplate', id='old',
                        command='platformold', label='Legacy', text='Offline')])
    else:
        tabs = [dict(id=name, slot='inspector.tabs', title=name) for name in ('lab', 'other')]
        manifest.update(schemaVersion=2, contributions=[dict(type='ui', **tab) for tab in tabs])
        component = dict(**identity, schemaVersion=1, title='Lab', description='Offline fixture',
                         panels=[dict(**tabs[0], entry='lab.html', protocol=1),
                                 dict(**tabs[1], entry=extra, protocol=1)],
                         actions={'take': dict(capability=CAPABILITY, localOnly=True)})
        files['panels/component.json'] = json.dumps(component).encode()
        files['panels/lab.html'] = b'<!doctype html><p>Local</p>'
    files['plugin.json'] = json.dumps(manifest).encode()
    with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as archive:
        for name, data in files.items():
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            archive.addfile(entry, io.BytesIO(data))
        if plugin == PANEL:
            entry = tarfile.TarInfo('panels/' + extra)
            if extra == 'link.html':
                entry.type = tarfile.SYMTYPE
                entry.linkname = 'lab.html'
                archive.addfile(entry)
            else:
                entry.size = len(files['panels/lab.html'])
                archive.addfile(entry, io.BytesIO(files['panels/lab.html']))
    raw = path.read_bytes()
    return dict(**identity, size=len(raw), sha256=hashlib.sha256(raw).hexdigest())


class Profile:
    def __init__(self, binary, root):
        self.binary = binary
        self.root = root
        self.env = environment(root)
        self.config = Path(self.env['RPI_WORK_CONFIG_DIR'])
        self.registries = (self.config / 'gpui-plugin-archives-v2.json',
                           self.config / 'gpui-plugin-archives.json')

    def run(self, *args, expected=0):
        return execute(self.binary, args, self.root, self.env, expected)

    def snapshot(self):
        return {p: p.read_bytes() for p in self.registries if p.exists()}

    def reject(self, label, *args):
        before = self.snapshot()
        try:
            self.run(*args, expected=1)
            require(self.snapshot() == before, 'registry changed')
        except Failure as error:
            raise Failure(f'{label}: {error}') from error

    def verify(self, *packages):
        listing = [line.split('\t') for line in self.run('list').splitlines()]
        require(sorted(row[:3] for row in listing) == sorted(
            [p['id'], p['version'], 'enabled'] for p in packages), 'unexpected CLI listing')
        # Store reads v2 first and keeps the pre-migration v1 snapshot on disk.
        current = next(iter(self.snapshot().values()), None)
        records = json.loads(current)['records'] if current is not None else []
        require(len(records) == len(packages), 'unexpected registry size')
        by_id = {r['manifest']['id']: r for r in records}
        for item in packages:
            plugin = item['id']
            record = by_id[plugin]
            require(record['manifest']['schemaVersion'] == (1 if plugin == OLD else 2) and
                    record['manifest']['version'] == item['version'] and record['enabled'] is True,
                    'wrong registration')
            require(record.get('inspector_grants', []) == ([CAPABILITY] if plugin == PANEL else []),
                    'wrong panel grants')
            digest = item['sha256']
            cache = self.config / 'gpui-plugin-tars' / (digest + '.tar')
            require(record['sha256'] == digest == hashlib.sha256(cache.read_bytes()).hexdigest(),
                    'archive digest mismatch')
        return by_id


def lifecycle(binary, root, checks):
    root.mkdir(mode=0o700)
    a = Profile(binary, root / 'A 插件')
    b = Profile(binary, root / 'B 插件')
    a.verify()
    b.verify()
    market = a.root / '本地 packages'
    market.mkdir()
    old_path = market / '旧 版.tar'
    old = package(old_path, OLD, '1.0.0')
    first_path = market / '新 版.tar'
    first = package(first_path, PANEL, '1.0.0')
    a.run('install', old_path.relative_to(a.root))
    legacy = a.verify(old)[OLD]
    checks.append('v1_relative_unicode_path')

    invalid = market / 'bad.tar'
    for name in ('../escape.html', r'sub\lab.html', 'C:/lab.html', 'CON.html',
                 'LAB.html', 'lab.html', 'link.html'):
        package(invalid, PANEL, '1.0.0', extra=name)
        a.reject(name, 'install', invalid, *GRANT)
        checks.append('reject_' + name)
    package(invalid, PANEL, '1.0.0', engine='>=999.0.0')
    a.reject('incompatible engine', 'install', invalid, *GRANT)
    checks.append('incompatible_engine')
    policy = a.config / 'gpui-plugin-policy.json'
    policy.write_text('{}', encoding='utf-8')
    a.reject('invalid policy', 'install', first_path, *GRANT)
    policy.unlink()
    checks.append('invalid_policy')
    a.reject('missing grant', 'install', first_path)
    a.reject('excess grant', 'install', first_path, *GRANT, '--grant-panel', 'node.read')
    a.run('install', first_path, *GRANT)
    require(a.verify(old, first)[OLD] == legacy, 'legacy registration changed')
    checks.append('mixed_v1_v2_exact_grants')

    b.verify()
    b.run('install', first_path, *GRANT)
    b.verify(first)
    other = b.snapshot()
    checks.append('separate_profiles_same_id')

    second_path = market / f'{PANEL}-2.0.0.tar'
    second = package(second_path, PANEL, '2.0.0')
    index = market / 'plugin-index.json'
    update = ('update', PANEL, '--source', market)
    index.write_text(json.dumps(dict(schemaVersion=2, plugins=[dict(second, sha256='0' * 64)])),
                     encoding='utf-8')
    a.reject('tampered index', *update, *GRANT)
    index.write_text(json.dumps(dict(schemaVersion=2, plugins=[second])), encoding='utf-8')
    a.reject('update without fresh grant', *update)
    a.verify(old, first)
    checks.append('digest_and_reapproval')
    a.run(*update, *GRANT)
    records = a.verify(old, second)
    require(records[OLD] == legacy and re.fullmatch(r'local:[0-9a-f]{64}', records[PANEL]['source']),
            'unexpected update source or collateral change')
    a.reject('downgrade', 'install', first_path, *GRANT)
    checks.append('update_local_source_no_downgrade')
    a.run('remove', PANEL)
    require(a.verify(old)[OLD] == legacy, 'legacy record changed on uninstall')
    a.reject('removed grant', 'install', second_path)
    a.run('install', second_path, *GRANT)
    a.verify(old, second)
    a.run('remove', OLD)
    a.verify(second)
    a.run('remove', PANEL)
    a.verify()
    checks.append('remove_reapprove_reinstall')
    require(b.snapshot() == other, 'other profile changed')
    b.verify(first)
    b.run('remove', PANEL)
    b.verify()
    checks.append('profile_isolation')


def sdk(binary, root, checks):
    env = environment(root)
    for name in ('client', 'work', 'context'):
        test = SDK / (name + '.test.mjs')
        output = execute(binary, ['--test', '--test-reporter=tap', test], root, env)
        counts = dict(re.findall(r'^# (tests|pass|skipped|todo) (\d+)$',
                                 output.replace('\r\n', '\n'), re.MULTILINE))
        require(int(counts['tests']) > 0 and counts['pass'] == counts['tests'] and
                counts['skipped'] == counts['todo'] == '0', 'incomplete SDK tests')
        checks.append(f'{test.name} ({counts["pass"]})')


def workers(binary, root, checks):
    output = execute(binary, [], root, environment(root), timeout=120)
    for marker in ('Worker IPC', 'Device notifications', 'Offline mailbox', 'Project worker Promise'):
        require(marker in output, 'missing worker suite completion marker')
        checks.append(marker)


def sandbox(binary, root, checks):
    output = execute(binary, ['--probe'], root, environment(root))
    require(output.strip() == 'restricted', 'missing sandbox probe result')
    checks.append('restricted')


def ui(binary, root, checks):
    env = environment(root)
    for case in UI_CASES:
        output = execute(binary, [case, '--test-threads=1'], root, env, timeout=90)
        require(case in output and 'test result: ok. 1 passed; 0 failed; 0 ignored;' in output,
                'missing UI test result')
        checks.append(case)


def measure(path, suite):
    if path is None:
        return dict(status='not_run', reason='no executable supplied')
    result = dict(status='failed', checks=[])
    try:
        binary = path.resolve(strict=True)
        digest = hashlib.sha256()
        with binary.open('rb') as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b''):
                digest.update(block)
        result['binarySha256'] = digest.hexdigest()
        with tempfile.TemporaryDirectory(prefix='plugin-') as temp:
            suite(binary, Path(temp).resolve() / 'run', result['checks'])
        result['status'] = 'passed'
    except Failure as error:
        result['reason'] = str(error)
    except (OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        result['reason'] = type(error).__name__
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path, help='local rpi-work executable')
    parser.add_argument('--node', type=Path, help='Node executable for offline SDK cases')
    parser.add_argument('--workers', type=Path, help='plugin_workers test executable')
    parser.add_argument('--sandbox', type=Path, help='worker_sandbox test executable')
    parser.add_argument('--ui', type=Path, help='work-desktop UI test executable')
    parser.add_argument('--report', type=Path, help='also save JSON to a new file')
    args = parser.parse_args()
    host = platform.system()
    suites = {'cli': measure(args.cli, lifecycle), 'sdk': measure(args.node, sdk),
              'workers': measure(args.workers, workers), 'sandbox': measure(args.sandbox, sandbox),
              'ui': measure(args.ui, ui)}
    passed = host in PLATFORMS and all(s['status'] != 'failed' for s in suites.values())
    report = dict(platform=host, release=platform.release(), architecture=platform.machine(),
                  python=platform.python_version(), selectedPassed=passed, suites=suites,
                  untestedPlatforms=[p for p in PLATFORMS if p != host],
                  uncovered=['native WebViews', 'native extensions', 'remote nodes', 'online catalogs']
                  + [name for name, result in suites.items() if result['status'] == 'not_run'])
    text = json.dumps(report, indent=2)
    print(text)
    if args.report:
        try:
            args.report.parent.mkdir(parents=True, exist_ok=True)
            with args.report.open('x', encoding='utf-8') as output:
                output.write(text + '\n')
        except OSError as error:
            print('Cannot save report:', type(error).__name__, file=sys.stderr)
            return 1
    return 0 if passed else 1


if __name__ == '__main__':
    sys.exit(main())
