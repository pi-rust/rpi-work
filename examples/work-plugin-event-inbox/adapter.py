"""Single-use local status webhook and manual sender. Python 3 standard library, POSIX TTY."""
import getpass
import hmac
import os
import re
import secrets
import select
import socket
import sys
import time
import warnings


HOST = '127.0.0.1'
LIFETIME = 120
MAX_ATTEMPTS = 12
FRAME_SECONDS = 2
MAX_FRAME = 512
TYPES = ('task', 'check')
STATES = ('running', 'done', 'failed')
REQUEST = b'POST /event HTTP/1.1'
RESPONSE = b'HTTP/1.1 200 OK'
ZH = (os.environ.get('LC_ALL') or os.environ.get('LANG', '')).lower().startswith('zh')


def tr(en, zh):
    return zh if ZH else en


def remaining(deadline):
    seconds = deadline - time.monotonic()
    if seconds <= 0:
        raise TimeoutError
    return seconds


def prompt(label, deadline=None):
    print(label, end=' ', flush=True)
    if deadline is not None and not select.select([sys.stdin], [], [], remaining(deadline))[0]:
        raise TimeoutError
    line = sys.stdin.readline(MAX_FRAME)
    if not line.endswith('\n'):
        raise ValueError
    if deadline is not None:
        remaining(deadline)
    return line[:-1]


def choose(label, values, deadline=None):
    value = prompt(label + ' [' + '/'.join(values) + ']', deadline)
    if value not in values:
        raise ValueError
    return value


def read_key():
    # Do not permit getpass's fallback to echoing input on an insecure stream.
    with warnings.catch_warnings():
        warnings.simplefilter('error', getpass.GetPassWarning)
        key = getpass.getpass(tr('Temporary shared key (64 lowercase hex digits) ',
                                 '临时共享密钥（64 位小写十六进制） '))
    if not re.fullmatch('[0-9a-f]{64}', key):
        raise ValueError
    return bytes.fromhex(key)


def invitation(port):
    return f'{port}.{int(time.time()) + LIFETIME}.{secrets.token_hex(16)}'


def parse_invite(token):
    if not re.fullmatch(r'[1-9][0-9]{0,4}\.[0-9]{10}\.[0-9a-f]{32}', token):
        raise ValueError
    port, expiry, _ = token.split('.')
    if int(port) > 65535 or not 0 < int(expiry) - time.time() <= LIFETIME:
        raise ValueError
    return int(port), int(expiry)


def signature(key, token, start, body):
    # Bind direction, route, endpoint, expiry, random subscription ID and exact bytes.
    data = b'\n'.join((b'inbox-v1', start, token.encode('ascii'), body))
    return hmac.digest(key, data, 'sha256').hex().encode('ascii')


def frame(key, token, start, body):
    port = token.split('.')[0]
    lines = [start]
    if start == REQUEST:
        lines.append(f'Host: {HOST}:{port}'.encode('ascii'))
    lines.extend([b'Content-Type: text/plain', f'Content-Length: {len(body)}'.encode('ascii'),
                  b'X-Inbox-Signature: ' + signature(key, token, start, body),
                  b'Connection: close', b'', body])
    return b'\r\n'.join(lines)


def receive(conn, key, token, start, deadline):
    # This private HTTP profile accepts exactly the headers emitted above. No Origin,
    # proxies, transfer codings, duplicate headers, alternate targets or keep-alive.
    limit = min(deadline, time.monotonic() + FRAME_SECONDS)
    data = b''
    while len(data) < MAX_FRAME:
        conn.settimeout(remaining(limit))
        chunk = conn.recv(MAX_FRAME - len(data))
        if not chunk:
            break
        data += chunk
        head, sep, body = data.partition(b'\r\n\r\n')
        if not sep:
            continue
        fields = head.split(b'\r\n')
        if fields[0] != start:
            break
        headers = {}
        for line in fields[1:]:
            name, value = line.split(b': ', 1)
            name = name.lower()
            if name in headers:
                raise ValueError
            headers[name] = value
        mac = headers.pop(b'x-inbox-signature', b'')
        length = headers.get(b'content-length', b'')
        if not re.fullmatch(rb'[1-9][0-9]?', length):
            break
        expected = {b'content-type': b'text/plain', b'content-length': length, b'connection': b'close'}
        if start == REQUEST:
            expected[b'host'] = f"{HOST}:{token.split('.')[0]}".encode('ascii')
        if headers != expected or not re.fullmatch(b'[a-f0-9]{64}', mac):
            break
        if len(body) < int(length):
            continue
        if len(body) != int(length) or not hmac.compare_digest(mac, signature(key, token, start, body)):
            break
        remaining(limit)
        parse_invite(token)
        return body
    raise ValueError


def review(event, deadline):
    print(tr('Copy only this event into Event Inbox', '仅将此事件复制到事件收件箱'), flush=True)
    print(event, flush=True)
    receipt = prompt(tr('Paste the read receipt', '粘贴已阅回执'), deadline)
    if receipt != 'R1.' + event[3:] + '.read':
        raise ValueError
    choose(tr('Confirm sending read for ', '确认发送已阅回执 ') + event, ('read',), deadline)


def accept_one(listener, token, key, kind, deadline, confirm):
    allowed = {f'{kind}.{state}'.encode('ascii') for state in STATES}
    for _ in range(MAX_ATTEMPTS):
        listener.settimeout(remaining(deadline))
        conn, addr = listener.accept()
        with conn:
            if addr[0] != HOST:
                continue
            try:
                body = receive(conn, key, token, REQUEST, deadline)
            except (ValueError, OSError):
                continue
            if body not in allowed:
                continue
            # Consume this invitation before exposing anything to the operator.
            listener.close()
            event = 'E1.' + token.split('.', 1)[1] + '.' + body.decode('ascii')
            confirm(event, deadline)
            parse_invite(token)
            conn.settimeout(remaining(deadline))
            conn.sendall(frame(key, token, RESPONSE, body + b'.read'))
            return
    raise ValueError


def listen(kind, key):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.bind((HOST, 0))
        token = invitation(listener.getsockname()[1])
        _, expiry = parse_invite(token)
        deadline = time.monotonic() + (expiry - time.time())
        listener.listen(1)
        print(tr('Local invitation', '本机邀请'), token, flush=True)
        accept_one(listener, token, key, kind, deadline, review)
    print(tr('Read receipt sent', '已发送已阅回执'))


def send(kind, key):
    state = choose(tr('State', '状态'), STATES)
    body = f'{kind}.{state}'.encode('ascii')
    token = prompt(tr('Local invitation', '本机邀请'))
    port, expiry = parse_invite(token)
    deadline = time.monotonic() + (expiry - time.time())
    choose(tr('Confirm sending ', '确认发送 ') + body.decode('ascii') + f' → {HOST}:{port}', ('send',), deadline)
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as conn:
        conn.settimeout(min(FRAME_SECONDS, remaining(deadline)))
        conn.connect((HOST, port))
        parse_invite(token)
        conn.settimeout(remaining(deadline))
        conn.sendall(frame(key, token, REQUEST, body))
        if not select.select([conn], [], [], remaining(deadline))[0]:
            raise TimeoutError
        if receive(conn, key, token, RESPONSE, deadline) != body + b'.read':
            raise ValueError
    print(tr('Verified read receipt', '已验证已阅回执'), kind, state)


def main():
    if len(sys.argv) != 1 or not sys.stdin.isatty() or not sys.stdout.isatty():
        raise ValueError
    action = choose(tr('Mode', '模式'), ('listen', 'send'))
    kind = choose(tr('Event type', '事件类型'), TYPES)
    key = read_key()
    if action == 'listen':
        choose(tr(f'Allow one event for up to {LIFETIME} s', f'允许在 {LIFETIME} 秒内接收一条事件'), ('listen',))
        listen(kind, key)
    else:
        send(kind, key)


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, KeyboardInterrupt, EOFError, getpass.GetPassWarning):
        sys.exit(tr('Stopped. No confirmed result. Do not retry automatically.', '已停止。结果未确认，请勿自动重试。'))
