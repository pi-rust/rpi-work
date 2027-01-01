"""Offline: python3 -I -B tests/e2e/enterprise-source.py /path/to/rpi-work"""
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import runpy
import secrets
import select
import ssl
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from types import SimpleNamespace
from urllib.parse import parse_qs


ROOT = Path(__file__).resolve().parents[2]
TOOL = ROOT / 'examples/work-plugin-enterprise-source/prepare.py'
ID, VERSION = 'enterprise.guide', '1.2.3'
MANIFEST = json.dumps(dict(schemaVersion=2, id=ID, version=VERSION, name='Reference',
                           engines={'work': '*'}, contributions=[dict(type='ui', id='guide',
                           slot='home.cards', title='Offline reference')])).encode()
DEVICE, TOKEN, GET = '/oauth/device_authorization', '/oauth/token', f'/plugins/{ID}/{VERSION}.tar'


def archive(*extra, manifest=MANIFEST, fmt=tarfile.USTAR_FORMAT):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode='w', format=fmt) as tar:
        for name, kind, data in [('plugin.json', tarfile.REGTYPE, manifest), *extra]:
            info = tarfile.TarInfo(name)
            info.type, info.size = kind, len(data)
            tar.addfile(info, io.BytesIO(data))
    return stream.getvalue()


PACKAGE = archive()
DIGEST = hashlib.sha256(PACKAGE).hexdigest()


def archive_cases():
    module = runpy.run_path(str(TOOL))
    args = SimpleNamespace(id=ID, version=VERSION)
    verify = module['verify']
    verify(archive(('dir/', b'5', b''), ('dir/one.txt', b'0', b'A')), args)
    bad = [archive((name, b'0', b'')) for name in ('../out', '/out', 'NUL', 'd\\a', 'a//b',
                                                  'Plugin.json', 'plugin.json', 'plugin.json/a')]
    bad.extend(archive(('entry', kind, b'')) for kind in (b'1', b'2', b'5', b'6', b'x', b'g', b'L'))
    bad.extend([archive(('Dir/a', b'0', b'a'), ('dir/b', b'0', b'b')),
                archive(*[(f'x{i}', b'0', b'') for i in range(512)]),
                archive(manifest=b' ' * 65536 + MANIFEST), archive(manifest=b'{"id":"other",' + MANIFEST[1:]),
                archive(manifest=MANIFEST.replace(VERSION.encode(), b'2.0.0')),
                archive(manifest=MANIFEST.replace(ID.encode(), b'other')),
                archive(fmt=tarfile.GNU_FORMAT), PACKAGE[:1536], PACKAGE[:-1],
                PACKAGE[:-1] + b'1', b'X' + PACKAGE[1:], bytes(1024), bytes(32 * 1024**2 + 512)])
    for index, data in enumerate(bad):
        try:
            verify(data, args)
        except (module['Refused'], tarfile.HeaderError, ValueError):
            continue
        raise AssertionError(('invalid archive accepted', index))
    print(f'USTAR validation passed ({len(bad)} rejections)')


def listener(root, env):
    # Only test setup invokes the local OpenSSL CLI. Keys stay in the disposable directory.
    config = root / 'test.cnf'
    config.write_text('''[req]
prompt = no
distinguished_name = dn
x509_extensions = v3
[dn]
CN = loopback
[v3]
subjectAltName = IP:127.0.0.1
basicConstraints = critical,CA:TRUE
keyUsage = critical,digitalSignature,keyCertSign
subjectKeyIdentifier = hash
''')
    cert, key = root / 'cert.pem', root / 'key.pem'
    subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
                    '-config', config, '-keyout', key, '-out', cert], cwd=root, env=env,
                   capture_output=True, check=True, timeout=15)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    server.origin = f'https://127.0.0.1:{server.server_port}'
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, str(cert)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        s = self.server
        body = parse_qs(self.rfile.read(int(self.headers['Content-Length'])).decode())
        assert 'Authorization' not in self.headers
        if self.path == DEVICE:
            assert body == {'client_id': ['public'], 'scope': ['plugins.read']}
            self.reply(dict(device_code=s.device, user_code='DEMO-ONLY', interval=1,
                            expires_in=60, verification_uri=s.origin + '/activate') | s.device_fields)
        elif self.path == TOKEN:
            assert body == {'client_id': ['public'], 'device_code': [s.device],
                            'grant_type': ['urn:ietf:params:oauth:grant-type:device_code']}
            if s.errors:
                self.reply(dict(error=s.errors.pop(0), error_description=s.secret), 400)
            else:
                self.reply(dict(token_type='Bearer', scope='plugins.read', access_token=s.secret,
                                expires_in=30) | s.token_fields)
        else:
            self.reply({}, 404)

    def do_GET(self):
        s = self.server
        if self.path != GET:
            self.reply({}, 404)
            return
        assert self.headers.get_all('Authorization') == ['Bearer ' + s.secret]
        self.reply(s.package)

    def reply(self, data, status=200):
        s = self.server
        s.calls.append((self.path, time.monotonic()))
        raw = data if isinstance(data, bytes) else json.dumps(data).encode()
        if self.path == s.redirect:
            status = 307
        self.send_response(status)
        if status == 307:
            self.send_header('Location', s.origin + '/trap')
        self.send_header('Content-Type', 'application/json' if self.path != GET else 'application/x-tar')
        self.send_header('Content-Length', str(s.lengths.get(self.path, len(raw))))
        self.end_headers()
        if self.path == s.delay:
            time.sleep(1.3)
        try:
            self.wfile.write(raw)
        except OSError:
            pass  # Deadline or over-limit response closed by the client.


def network_cases(server, root, env):
    output = root / 'guide.tar'
    log = root / 'tls.log'
    env = dict(env, SSLKEYLOGFILE=str(log), HTTPS_PROXY='http://127.0.0.1:1', NO_PROXY='')

    def case(expected, *, ok=False, answer=b'DOWNLOAD\n', device=None, token=None, errors=(),
             redirect=None, delay=None, lengths=None, package=PACKAGE, digest=None, race=False,
             trust=True, origin=None, extra=(), zh=False, existing=False):
        s = server
        s.calls, s.errors = [], list(errors)
        s.device, s.secret = secrets.token_hex(24), secrets.token_hex(32)
        s.device_fields, s.token_fields = device or {}, token or {}
        s.redirect, s.delay, s.lengths, s.package = redirect, delay, lengths or {}, package
        cmd = [sys.executable, '-I', '-B', TOOL, '--origin', origin or s.origin, '--client-id', 'public',
               '--id', ID, '--version', VERSION, '--sha256', digest or hashlib.sha256(package).hexdigest(),
               '--output', output, *extra]
        settings = dict(env, LANG='zh_CN.UTF-8' if zh else 'C')
        if not trust:
            settings.pop('SSL_CERT_FILE')
        master, slave = os.openpty()
        transcript = b''
        try:
            with subprocess.Popen(cmd, cwd=root, env=settings, stdin=slave, stdout=slave, stderr=slave) as proc:
                try:
                    end = time.monotonic() + 18
                    confirmed = False
                    while proc.poll() is None:
                        assert time.monotonic() < end, 'client hung'
                        if select.select([master], [], [], 0.05)[0]:
                            transcript += os.read(master, 8192)
                        if not confirmed and b'DOWNLOAD' in transcript:
                            assert b'DEMO-ONLY' in transcript and s.origin.encode() + b'/activate' in transcript
                            if answer != b'DOWNLOAD\n':
                                time.sleep(1.1)
                            assert [path for path, _ in s.calls] == [DEVICE]
                            if race:
                                output.symlink_to(root / 'absent')
                            os.write(master, answer)
                            confirmed = True
                    while select.select([master], [], [], 0)[0]:
                        transcript += os.read(master, 8192)
                finally:
                    if proc.poll() is None:
                        proc.kill()
        finally:
            os.close(master)
            os.close(slave)
        assert s.device.encode() not in transcript and s.secret.encode() not in transcript
        assert b'Traceback' not in transcript and b'forbidden-argument' not in transcript and not log.exists()
        assert proc.returncode == (0 if ok else 1), (expected, proc.returncode, transcript)
        assert [path for path, _ in s.calls] == expected, (expected, s.calls, transcript)
        if zh:
            assert '已取消'.encode() in transcript
        if race:
            assert output.is_symlink() and not output.exists()
            output.unlink()
        elif existing:
            assert output.read_bytes() == PACKAGE
        elif ok:
            assert output.read_bytes() == PACKAGE and output.stat().st_mode & 0o777 == 0o600
            assert DIGEST.encode() in transcript
        else:
            assert not os.path.lexists(output)
        assert not list(root.glob('.download-*'))

    d, t, g = [DEVICE], [DEVICE, TOKEN], [DEVICE, TOKEN, GET]
    for suffix in ('/', '#x', '?y', '/@bad', '@other', '/..', '%20'):
        case([], origin=server.origin + suffix)
    case([], origin=server.origin.replace('https:', 'http:'))
    case([], extra=['--access-token', 'forbidden-argument'])
    case([], trust=False)
    case([], digest='a' * 63)
    case(d, device={'scope': 'admin'})
    case(d, answer=b'no\n', zh=True)
    case(d, device={'verification_uri': server.origin + '@other/activate'})
    case(d, device={'verification_uri': 'https://127.0.0.1/activate'})
    case(d, device={'user_code': 'bad\ncode'})
    case(d, device={'expires_in': 1})
    case(d, device={'interval': False})
    case(d, lengths={DEVICE: 16385})
    for path, calls in zip(g, (d, t, g)):
        case(calls, redirect=path)
    for error in ('access_denied', 'expired_token', 'invalid_grant'):
        case(t, errors=[error])
    for fields in ({'scope': 'plugins.read admin'}, {'expires_in': 0}, {'expires_in': 301},
                   {'refresh_token': 'unused'}, {'access_token': 'abc\r\nX: a'}):
        case(t, token=fields)
    case(t, delay=TOKEN, device={'expires_in': 2})
    case(g, delay=GET, token={'expires_in': 1})
    case(g, lengths={GET: 32 * 1024**2 + 1})
    case(g, lengths={GET: len(PACKAGE) + 1})
    case(g, digest='0' * 64)
    case(g, package=archive(manifest=MANIFEST.replace(ID.encode(), b'other')))
    case(g, package=archive(('link', b'2', b'')))
    case(g, race=True)
    case([DEVICE, TOKEN, TOKEN, TOKEN, GET], errors=['authorization_pending', 'slow_down'], ok=True)
    times = [stamp for _, stamp in server.calls]
    assert all(b - a >= interval for a, b, interval in zip(times, times[1:], (1, 1, 6)))
    # Replaying the same command may never overwrite the reviewed bytes or start a login.
    case([], existing=True)
    print('Loopback TLS, device consent, expiry, polling, denial, redirects, limits and digest passed')
    return output


def publication_cases(root):
    module = runpy.run_path(str(TOOL))
    destination = root / 'protected' / 'new.tar'
    destination.parent.mkdir(mode=0o700)
    for mode, budget, expected in [(0o700, -1, 'timeout'), (0o770, 30, 'file')]:
        destination.parent.chmod(mode)
        try:
            module['publish'](destination, PACKAGE, time.monotonic() + budget)
        except module['Refused'] as error:
            assert error.args == (expected,) and not list(destination.parent.iterdir())
        else:
            raise AssertionError('unsafe publication')


def review(cli, root, env, output):
    def run(*args, ok=True):
        result = subprocess.run([cli, *args], cwd=root, env=env, text=True, capture_output=True,
                                stdin=subprocess.DEVNULL, timeout=15)
        assert result.returncode in ((0,) if ok else (1, 2)), (args, result.stderr)
        return result.stdout

    kit = root / 'kit.json'
    kit.write_text(json.dumps(dict(schemaVersion=1, packages=[dict(archive=output.name, id=ID,
                          version=VERSION, sha256=DIGEST, stage=1)])))
    assert json.loads(run('plugin-kit', 'inspect', kit))['nextStage'] == 1
    assert not run('list')
    policy = Path(env['RPI_WORK_CONFIG_DIR']) / 'gpui-plugin-policy.json'
    policy.write_text(json.dumps(dict(schemaVersion=1, expiresAt=4102444800, deny=[], allow=[])))
    run('install', output, ok=False)
    assert not run('list')
    policy.unlink()
    run('install', output)
    listing = run('list')
    assert ID in listing and VERSION in listing
    registry = Path(env['RPI_WORK_CONFIG_DIR']) / 'gpui-plugin-archives-v2.json'
    record, = json.loads(registry.read_text())['records']
    assert record['sha256'] == DIGEST and 'source' not in record and 'inspector_grants' not in record
    print('Isolated CLI review, policy refusal and manual direct installation passed')


def main(binary):
    cli = Path(binary).resolve(strict=True)
    archive_cases()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
        for key in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_CODING_AGENT_DIR', 'RPI_WORK_DATA_DIR'):
            path = root / key
            path.mkdir(mode=0o700)
            env[key] = str(path)
        publication_cases(root)
        server, cert = listener(root, env)
        try:
            output = network_cases(server, root, dict(env, SSL_CERT_FILE=cert))
        finally:
            server.shutdown()
            server.server_close()
        review(cli, root, env, output)


if __name__ == '__main__':
    main(*sys.argv[1:])
