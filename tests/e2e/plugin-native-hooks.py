"""Run stateless native approval and result hooks in an isolated real RPC session."""
from pathlib import Path
from queue import Queue
import json
import os
import subprocess
import sys
import tempfile
import threading
import uuid

runtime, library = [Path(path).resolve(strict=True) for path in sys.argv[1:]]
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp).resolve()
    (root / 'allowed.txt').write_text('public fixture')
    (root / 'blocked.txt').write_text('must stay private')
    env = dict(HOME=str(root), TMPDIR=str(root), PATH=os.environ['PATH'], RPI_CODING_AGENT_DIR=str(root / 'agent'))
    args = [runtime, '--mode', 'rpc', '--no-session', '--no-context-files', '--no-skills',
            '--no-prompt-templates', '--local-only', '--extension', library,
            '--tools', 'read', '--provider', 'anthropic', '--api-key', 'offline-fixture']
    with subprocess.Popen(args, cwd=root, env=env, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        queue = Queue()
        def collect():
            for line in proc.stdout:
                queue.put(json.loads(line))
            queue.put(None)
        threading.Thread(target=collect, daemon=True).start()
        def call(kind, **arguments):
            request_id = str(uuid.uuid4())
            proc.stdin.write(json.dumps(dict(type=kind, id=request_id, **arguments)) + '\n')
            proc.stdin.flush()
            while True:
                message = queue.get(timeout=8)
                assert message is not None, 'native host exited'
                assert message['type'] not in ('agent_start', 'agent_settled')
                if message.get('id') == request_id:
                    assert message['success'], message
                    return message.get('data')
        try:
            assert queue.get(timeout=10)['sessionToolsVersion'] == 1
            tool, = call('list_session_tools', names=['read'])['tools']
            def read(path):
                return call('call_session_tool', callId=str(uuid.uuid4()), name='read',
                            schemaId=tool['schemaId'], arguments={'path':path})
            result = read('allowed.txt')
            assert not result['isError'] and 'public fixture' in result['text'] and '[read reviewed]' in result['text'], result
            denied = read('blocked.txt')
            assert denied['isError'] and 'must stay private' not in denied['text'], denied
            call('stop')
            assert proc.wait(timeout=10) == 0
        finally:
            if proc.poll() is None:
                proc.kill()
print('PASS native tool veto and successful output transformation')
