"""Interactive, single-origin RFC 8628 client for one offline WorkrPi import."""
import argparse
import hashlib
import http.client
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import signal
import ssl
import sys
import tarfile
import time
from urllib.parse import urlencode, urlsplit


# Enterprise wire profile. Never accept endpoints or permission changes from responses.
DEVICE = '/oauth/device_authorization'
TOKEN = '/oauth/token'
GRANT = 'urn:ietf:params:oauth:grant-type:device_code'
SCOPE = 'plugins.read'
TOTAL_SECONDS = 300
SOCKET_SECONDS = 15
DEFAULT_INTERVAL = 5  # RFC 8628 section 3.5 also mandates +5 after slow_down.
MAX_JSON = 16 * 1024
# Upper bounds in work-plugin-api archive.rs and lib.rs.
MAX_ARCHIVE = 32 * 1024 * 1024
MAX_MANIFEST = 64 * 1024
MAX_ENTRIES = 512
BLOCK = tarfile.BLOCKSIZE
MESSAGES = {
    'args': ('Invalid arguments. See --help.', '参数无效，请查看 --help。'),
    'terminal': ('Use a private interactive terminal.', '请使用私密交互终端。'),
    'confirm': ('Open {uri} yourself. Enter {code} only there. Check {scope} for {id} {version}.\n'
                'After approval, type DOWNLOAD to poll and fetch this archive: ',
                '请自行打开 {uri}，仅在该站输入 {code}。核对 {id} {version} 的 {scope} 授权。\n'
                '授权后输入 DOWNLOAD 确认轮询并下载此归档：'),
    'cancel': ('Cancelled.', '已取消。'),
    'timeout': ('Authorization or request expired.', '授权或请求已过期。'),
    'denied': ('Authorization denied or expired.', '授权被拒绝或已过期。'),
    'failed': ('Secure request or response validation failed.', '安全请求或响应校验失败。'),
    'digest': ('Archive SHA-256 mismatch.', '归档 SHA-256 不匹配。'),
    'archive': ('Invalid USTAR or plugin identity.', 'USTAR 或插件身份无效。'),
    'file': ('Choose a writable directory and a new file.', '请选择可写目录和全新文件。'),
    'ok': ('Verified {id} {version} SHA-256 {digest}. Review before installing.',
           '已核验 {id} {version} SHA-256 {digest}。请先审核再安装。'),
}


def tr(key, **values):
    locale = os.getenv('LC_ALL') or os.getenv('LC_MESSAGES') or os.getenv('LANG', '')
    return MESSAGES[key][locale.lower().startswith('zh')].format(**values)


class Refused(Exception):
    pass


def require(condition, key='failed'):
    if not condition:
        raise Refused(key)


class Parser(argparse.ArgumentParser):
    def error(self, message):
        # argparse normally repeats unknown options, potentially including secrets.
        raise Refused('args')


def arguments():
    parser = Parser(allow_abbrev=False)
    for option in ('origin', 'client-id', 'id', 'version', 'sha256', 'output'):
        parser.add_argument('--' + option, required=True)
    args = parser.parse_args()
    require(re.fullmatch(r'https://[A-Za-z0-9.-]{1,253}(?::[1-9][0-9]{0,4})?', args.origin), 'args')
    source = urlsplit(args.origin)
    host = source.hostname
    label = r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?'
    if re.fullmatch(r'[0-9.]+', host):
        ipaddress.IPv4Address(host)
    else:
        parts = host.split('.')
        require(len(parts) > 1 and re.match('[a-z]', parts[-1]) and
                all(re.fullmatch(label, part) for part in parts), 'args')
    require(source.port is None or 1 <= source.port <= 65535, 'args')
    require(re.fullmatch(r'[A-Za-z0-9._-]{1,128}', args.client_id), 'args')
    require(len(args.id) <= 64 and all(re.fullmatch(r'[a-z][a-z0-9-]*(?<!-)', part)
                                       for part in args.id.split('.')), 'args')
    number = r'(?:0|[1-9][0-9]*)'
    pre = rf'(?:{number}|[0-9]*[a-zA-Z-][a-zA-Z0-9-]*)'
    version = rf'{number}\.{number}\.{number}(?:-{pre}(?:\.{pre})*)?(?:\+[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*)?'
    require(len(args.version) <= 64 and re.fullmatch(version, args.version), 'args')
    require(re.fullmatch('[a-f0-9]{64}', args.sha256), 'args')
    require(args.output and not args.output.endswith('/') and not os.path.lexists(args.output), 'file')
    return args, source


def object_only(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs))
    return result


def parse_json(data):
    def invalid(_):
        raise ValueError()

    obj = json.loads(data.decode('utf-8'), object_pairs_hook=object_only, parse_constant=invalid)
    require(type(obj) is dict)
    return obj


def remaining(deadline):
    seconds = deadline - time.monotonic()
    require(seconds > 0, 'timeout')
    return seconds


def expire(*_):
    raise Refused('timeout')


def arm(deadline):
    # Bound interactive input, resolver, headers and slow body reads together.
    signal.setitimer(signal.ITIMER_REAL, remaining(deadline))
    return deadline


def request(source, context, deadline, path, *, form=None, bearer=None):
    # HTTPSConnection connects directly and does not follow redirects or carry cookies.
    connection = http.client.HTTPSConnection(source.hostname, source.port, context=context,
                                             timeout=min(SOCKET_SECONDS, remaining(deadline)))
    try:
        connection.connect()
        remaining(deadline)
        if form is not None:
            connection.request('POST', path, urlencode(form),
                               {'Content-Type': 'application/x-www-form-urlencoded'})
            statuses = (200, 400) if path == TOKEN else (200,)
            limit = MAX_JSON
        else:
            connection.request('GET', path, headers={'Authorization': 'Bearer ' + bearer})
            statuses = (200,)
            limit = MAX_ARCHIVE
        with connection.getresponse() as response:
            require(response.status in statuses)
            require(response.getheader('Transfer-Encoding') is None and
                    response.getheader('Content-Encoding') is None)
            length = response.getheader('Content-Length', '')
            require(re.fullmatch('[1-9][0-9]{0,7}', length) and int(length) <= limit)
            if form is not None:
                require(response.headers.get_content_type() == 'application/json')
            data = response.read(int(length))
            require(len(data) == int(length))
            remaining(deadline)
            return response.status, data
    finally:
        connection.close()


def positive(value):
    require(type(value) is int and 0 < value <= 2**31 - 1)
    return value


def login(args, source, context, deadline):
    started = time.monotonic()
    _, data = request(source, context, deadline, DEVICE,
                      form={'client_id': args.client_id, 'scope': SCOPE})
    device = parse_json(data)
    until = arm(min(deadline, started + positive(device['expires_in'])))
    uri = device['verification_uri']
    require(re.fullmatch(re.escape(args.origin) + r'/[A-Za-z0-9_-]+(?:/[A-Za-z0-9_-]+)*/?', uri)
            and len(uri) <= 512)
    require(re.fullmatch('[A-Za-z0-9-]{4,32}', device['user_code']))
    require(re.fullmatch(r'[!-~]{1,2048}', device['device_code']))
    require(device.get('scope', SCOPE) == SCOPE and device['device_code'] != device['user_code'])
    interval = positive(device.get('interval', DEFAULT_INTERVAL))
    print(tr('confirm', uri=uri, code=device['user_code'], scope=SCOPE, id=args.id,
             version=args.version), end='', file=sys.stderr, flush=True)
    require(sys.stdin.readline(16) == 'DOWNLOAD\n', 'cancel')
    while True:
        require(interval < remaining(until), 'timeout')
        time.sleep(interval)
        started = time.monotonic()
        status, data = request(source, context, until, TOKEN, form={
            'grant_type': GRANT, 'device_code': device['device_code'], 'client_id': args.client_id})
        token = parse_json(data)
        if status == 200:
            require('error' not in token and 'refresh_token' not in token)
            require(token['token_type'].lower() == 'bearer' and token['scope'] == SCOPE)
            require(re.fullmatch(r'[A-Za-z0-9._~+/-]{1,4096}={0,2}', token['access_token']))
            lifetime = positive(token['expires_in'])
            require(lifetime <= TOTAL_SECONDS)
            remaining(until)
            return token['access_token'], arm(min(deadline, started + lifetime))
        require('access_token' not in token and 'refresh_token' not in token)
        if token['error'] == 'slow_down':
            interval += DEFAULT_INTERVAL
        elif token['error'] != 'authorization_pending':
            raise Refused('denied')


def download(args, source):
    signal.signal(signal.SIGALRM, expire)
    deadline = arm(time.monotonic() + TOTAL_SECONDS)
    # Explicit verified context avoids SSLKEYLOGFILE logging by create_default_context.
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    # Some LibreSSL builds ignore SSL_CERT_FILE during default trust discovery.
    if 'SSL_CERT_FILE' in os.environ:
        context.load_verify_locations(cafile=os.environ['SSL_CERT_FILE'])
    else:
        context.load_default_certs()
    bearer, until = login(args, source, context, deadline)
    path = f'/plugins/{args.id}/{args.version}.tar'
    _, data = request(source, context, until, path, bearer=bearer)
    return data, until


def check_path(name):
    parts = name.split('/')
    require(len(name) <= 160 and len(parts) <= 12)
    for part in parts:
        require(re.fullmatch(r'[A-Za-z0-9_-][A-Za-z0-9_.-]{0,95}(?<!\.)', part))
        require(not re.fullmatch('CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]', part.split('.')[0].upper()))


def verify(data, args):
    # Parse each raw POSIX block independently. TarFile iteration can hide PAX/GNU entries.
    require(len(data) <= MAX_ARCHIVE and len(data) % BLOCK == 0)
    seen, files, parents, spelling = set(), set(), set(), {}
    offset = 0
    while data[offset:offset + BLOCK] != bytes(BLOCK):
        header = data[offset:offset + BLOCK]
        require(len(seen) < MAX_ENTRIES and header[257:265] == tarfile.POSIX_MAGIC)
        require(header[156:157] in (b'0', b'\0', b'5') and not any(header[157:257]))
        require(re.fullmatch(rb' *[0-7]+[\0 ]*', header[124:136]))
        for field in (header[:100], header[345:500]):
            require(not any(field.partition(b'\0')[2]))
        entry = tarfile.TarInfo.frombuf(header, 'ascii', 'strict')
        # TarInfo normalizes repeated trailing slashes and legacy file-as-directory headers.
        require(entry.type == header[156:157] and not header[:100].rstrip(b'\0').endswith(b'//'))
        name = entry.name
        check_path(name)
        require(name not in seen)
        seen.add(name)
        for index, char in enumerate(name + '/'):
            if char == '/':
                part = name[:index]
                require(spelling.setdefault(part.lower(), part) == part)
                if part != name:
                    parents.add(part)
        offset += BLOCK
        end = offset + entry.size
        require(end <= len(data))
        if entry.isdir():
            require(entry.size == 0)
        else:
            files.add(name)
            if name == 'plugin.json':
                require(entry.size <= MAX_MANIFEST)
                manifest = parse_json(data[offset:end])
                require(manifest['id'] == args.id and manifest['version'] == args.version)
        offset = (end + BLOCK - 1) // BLOCK * BLOCK
        require(not any(data[end:offset]))
    require('plugin.json' in files and not files & parents and seen - files <= parents)
    require(len(data) - offset >= 2 * BLOCK and not any(memoryview(data)[offset:]))


def publish(path, data, until):
    # Pin the directory. An atomic hard link cannot replace a late file or symlink.
    directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        # Another writer must not be able to substitute the staging name before link().
        parent = os.fstat(directory)
        require(parent.st_uid == os.geteuid() and not parent.st_mode & 0o022, 'file')
        temp = '.download-' + secrets.token_hex(16)
        fd = os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=directory)
        try:
            with os.fdopen(fd, 'wb') as output:
                require(output.write(data) == len(data), 'file')
                output.flush()
                os.fsync(output.fileno())
            remaining(until)
            os.link(temp, path.name, src_dir_fd=directory, dst_dir_fd=directory, follow_symlinks=False)
        finally:
            os.unlink(temp, dir_fd=directory)
    finally:
        os.close(directory)


def main():
    failure = 'args'
    try:
        args, source = arguments()
        require(os.name == 'posix' and sys.stdin.isatty() and sys.stderr.isatty()
                and os.ttyname(0) == os.ttyname(2), 'terminal')
        failure = 'failed'
        try:
            data, until = download(args, source)
            require(hashlib.sha256(data).hexdigest() == args.sha256, 'digest')
            failure = 'archive'
            verify(data, args)
            remaining(until)
        finally:
            # A socket timeout may win the race with SIGALRM during shutdown.
            signal.setitimer(signal.ITIMER_REAL, 0)
        failure = 'file'
        publish(Path(args.output), data, until)
        print(tr('ok', id=args.id, version=args.version, digest=args.sha256))
        return 0
    except Refused as error:
        failure = error.args[0] if error.args[0] != 'failed' else failure
    except KeyboardInterrupt:
        failure = 'cancel'
    except Exception:
        # Never echo exception messages, response bodies or request headers.
        pass
    print(tr(failure), file=sys.stderr)
    return 1


if __name__ == '__main__':
    sys.exit(main())
