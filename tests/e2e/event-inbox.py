"""Offline POSIX loopback and pseudo-terminal checks. Pass --cli PATH and --browser for all tests."""
import argparse
import contextlib
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import pty
import re
import secrets
import select
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
EXAMPLE = ROOT / 'examples/work-plugin-event-inbox'
SCRIPT = EXAMPLE / 'adapter.py'
spec = importlib.util.spec_from_file_location('adapter', SCRIPT)
adapter = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(adapter)


def installation(cli, root):
    env = dict(PATH=os.environ['PATH'], TMPDIR=str(root))
    for name in ('HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR'):
        directory = root / name
        directory.mkdir(mode=0o700)
        env[name] = str(directory)

    def run(*args, ok=True):
        result = subprocess.run([cli, *args], cwd=root, env=env, stdin=subprocess.DEVNULL,
                                timeout=30, text=True, capture_output=True)
        assert result.returncode >= 0 and (result.returncode == 0) == ok, result.stderr
        return result.stdout

    def archive(name, extra=False):
        source = root / name
        entries = ['plugin.json', 'panels/component.json', 'panels/inbox.html']
        if extra:
            entries.append('adapter.py')
        with tarfile.open(source, 'w', format=tarfile.USTAR_FORMAT) as tar:
            for item in entries:
                tar.add(EXAMPLE / item, arcname=item)
        return source

    identity = 'example.event-inbox'
    assert not run('list')
    run('install', archive('extra.tar', True), ok=False)
    assert not run('list')
    source = archive('inbox.tar')
    # The registry serializes the default fields of v2 UI contributions.
    expected = json.loads((EXAMPLE / 'plugin.json').read_text())
    expected['resources'] = []
    expected['contributions'][0].update(order=0, metric=None, tool=None, action=None, fields=[])
    for _ in range(2):
        run('install', source)
        assert run('list').split('\t')[0] == identity
        registry = Path(env['RPI_WORK_CONFIG_DIR']) / 'gpui-plugin-archives-v2.json'
        record, = json.loads(registry.read_text())['records']
        assert record['manifest'] == expected
        assert record['sha256'] == hashlib.sha256(source.read_bytes()).hexdigest()
        assert not record.get('inspector_grants')
        run('remove', identity)
        assert not run('list')
    print('Clean CLI install, undeclared file rejection, removal and reinstall passed')


class Terminal:
    def __init__(self, root, key):
        self.key = key
        self.fd, slave = pty.openpty()
        self.pending = b''
        self.process = subprocess.Popen([sys.executable, '-I', '-B', SCRIPT], cwd=root,
                                        env={'LANG':'C', 'HOME':str(root), 'TMPDIR':str(root)},
                                        stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=4)
        os.close(self.fd)

    def expect(self, pattern):
        deadline = time.monotonic() + 6
        while True:
            match = re.search(pattern, self.pending)
            if match:
                self.pending = self.pending[match.end():]
                return match
            if not select.select([self.fd], [], [], max(0, deadline-time.monotonic()))[0]:
                raise AssertionError(f'Terminal timeout waiting for {pattern!r}')
            data = os.read(self.fd, 4096)
            assert data, 'Unexpected terminal EOF'
            self.pending += data
            if self.key.hex().encode() in self.pending:
                raise AssertionError('Key echoed')

    def enter(self, prompt, value):
        self.expect(prompt)
        os.write(self.fd, value + b'\n')

    def start(self, mode):
        self.enter(b'Mode ', mode)
        self.enter(b'Event type ', b'task')
        self.enter(b'64 lowercase hex digits', self.key.hex().encode())
        if mode == b'listen':
            self.enter(b'Allow one event', b'listen')
            return self.expect(rb'Local invitation (\d+\.\d+\.[a-f0-9]{32})')[1].decode()
        self.enter(b'State ', b'done')


def refused(port):
    with socket.socket() as conn:
        conn.settimeout(1)
        assert conn.connect_ex((adapter.HOST, port)) != 0


def rejected(port, packet):
    with socket.create_connection((adapter.HOST, port), timeout=2) as conn:
        conn.sendall(packet)
        conn.shutdown(socket.SHUT_WR)
        try:
            assert conn.recv(1) == b''
        except ConnectionResetError:
            pass


def exchange(root, browser, cancel=False):
    key = secrets.token_bytes(32)
    with contextlib.ExitStack() as stack:
        receiver = Terminal(root, key)
        stack.callback(receiver.close)
        sender = Terminal(root, key)
        stack.callback(sender.close)
        sender.start(b'send')
        invite = receiver.start(b'listen')
        port, _ = adapter.parse_invite(invite)
        packet = adapter.frame(key, invite, adapter.REQUEST, b'task.done')
        if not cancel:
            wrong = adapter.invitation(port)
            for malformed in [
                packet.replace(b'Host: 127.0.0.1:', b'Host: localhost:'),
                packet.replace(b'Host:', b'Origin: null\r\nHost:'),
                packet.replace(b'Host:', b'Host: invalid\r\nhost:'),
                packet.replace(b'Content-Length:', b'Transfer-Encoding: chunked\r\nContent-Length:'),
                packet.replace(b'/event ', b'/event?test '),
                packet.replace(b'X-Inbox-Signature:', b'Unused:'),
                packet.replace(b'task.done', b'task.fail'),
                adapter.frame(key, wrong, adapter.REQUEST, b'task.done'),
                adapter.frame(key, invite, adapter.REQUEST, b'check.done'),
                adapter.frame(key, invite, adapter.REQUEST, b'task.https://invalid.example/'),
                b'X' * (adapter.MAX_FRAME + 1),
            ]:
                rejected(port, malformed)
        sender.enter(b'Local invitation', invite.encode())
        sender.enter(b'Confirm sending', b'send')
        line = receiver.expect(rb'(E1\.\d+\.[0-9a-f]{32}\.task\.done)')[1]
        assert line == b'E1.' + invite.split('.', 1)[1].encode() + b'.task.done'
        refused(port)  # the signed request cannot be replayed while review is pending
        receipt = b'R1.' + line[3:] + b'.read'
        if cancel:
            receiver.enter(b'Paste the read receipt', receipt.replace(b'done', b'failed'))
            for terminal in (receiver, sender):
                terminal.expect(b'No confirmed result')
                assert terminal.process.wait(timeout=4) == 1
        else:
            if browser:
                result = subprocess.run(['node', Path(__file__).with_suffix('.cjs'), '--exchange'],
                                        input=line, capture_output=True, timeout=35, check=True)
                assert result.stdout == receipt
                receipt = result.stdout
            receiver.enter(b'Paste the read receipt', receipt)
            receiver.enter(b'Confirm sending read', b'read')
            receiver.expect(b'Read receipt sent')
            sender.expect(b'Verified read receipt task done')
            for terminal in (receiver, sender):
                assert terminal.process.wait(timeout=4) == 0
        refused(port)


def boundaries(root):
    result = subprocess.run([sys.executable, '-I', '-B', SCRIPT], cwd=root, capture_output=True,
                            env={'LANG':'zh_CN.UTF-8'}, input=b'listen\n', timeout=4)
    assert result.returncode == 1 and '已停止' in result.stderr.decode() and not result.stdout
    key = secrets.token_bytes(32)
    for token in ('0', '65536.1234567890.' + 'a'*32, 'https://invalid.example/', '1.0000000000.' + 'a'*32):
        try:
            adapter.parse_invite(token)
            raise AssertionError('Invalid invitation accepted')
        except ValueError:
            pass
    with socket.socket() as listener:
        listener.bind((adapter.HOST, 0))
        listener.listen(1)
        port = listener.getsockname()[1]
        token = adapter.invitation(port)
        with socket.create_connection((adapter.HOST, port), timeout=1) as peer:
            peer.sendall(adapter.frame(key, token, adapter.REQUEST, b'check.running'))

            def late(event, deadline):
                assert event.endswith('.check.running')
                clock.return_value = deadline + 1

            try:
                with mock.patch.object(time, 'monotonic', return_value=time.monotonic()) as clock:
                    adapter.accept_one(listener, token, key, 'check', time.monotonic()+1, late)
                raise AssertionError('Late confirmation accepted')
            except TimeoutError:
                assert peer.recv(1) == b''
    with socket.socket() as listener, mock.patch.object(adapter, 'MAX_ATTEMPTS', 1):
        listener.bind((adapter.HOST, 0))
        listener.listen(1)
        port = listener.getsockname()[1]
        token = adapter.invitation(port)
        with socket.create_connection((adapter.HOST, port), timeout=2) as peer:
            peer.sendall(adapter.frame(key, token, adapter.REQUEST, b'task.done'))
            try:
                adapter.accept_one(listener, token, key, 'check', time.monotonic()+1, None)
                raise AssertionError('Quota bypassed')
            except ValueError:
                assert peer.recv(1) == b''
    a, b = socket.socketpair()
    with a, b:
        a.sendall(adapter.frame(secrets.token_bytes(32), token, adapter.RESPONSE, b'task.done.read'))
        try:
            adapter.receive(b, key, token, adapter.RESPONSE, time.monotonic()+1)
            raise AssertionError('Untrusted response accepted')
        except ValueError:
            pass


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', type=Path)
    parser.add_argument('--browser', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        if args.cli:
            installation(args.cli.resolve(), root)
        boundaries(root)
        exchange(root, args.browser)
        exchange(root, False, cancel=True)
        print('Loopback, hidden input, replay, quota, expiry, cancellation and signed receipts passed',
              '(with Chromium)' if args.browser else '(terminal only)')
