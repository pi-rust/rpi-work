"""Check native tool discovery, execution, receipt recovery and live removal.

Pass the rpi executable and the trusted plugin-stub library from the same build.
No model is contacted. Run from a checkout with the live tool ABI enabled.
"""
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
import sys
import tempfile
import threading
import time
import uuid


def exercise(proc):
    output = Queue()

    def collect():
        for line in proc.stdout:
            output.put(json.loads(line))
        output.put(None)

    threading.Thread(target=collect, daemon=True).start()
    ready = output.get(timeout=10)
    assert ready and ready['type'] == 'ready' and ready['sessionToolsVersion'] == 1
    assert 'get_session_tool_call' in ready['supportedCommands']

    def command(kind, *, success=True, **args):
        request = str(uuid.uuid4())
        proc.stdin.write(json.dumps(dict(type=kind, id=request, **args)) + '\n')
        proc.stdin.flush()
        deadline = time.monotonic() + 8
        while True:
            msg = output.get(timeout=max(0, deadline - time.monotonic()))
            assert msg is not None, 'runtime exited'
            assert msg['type'] not in ('agent_start', 'agent_settled'), 'unexpected model turn'
            if msg.get('id') == request:
                assert msg['success'] == success, msg
                return msg.get('data')

    def catalog(live):
        expected = {'echo', 'live_echo'} if live else {'echo'}
        deadline = time.monotonic() + 4
        while True:
            result = command('list_session_tools', names=['echo', 'live_echo', 'bash'])
            tools = {item['name']: item['schemaId'] for item in result['tools']}
            if tools.keys() == expected:
                return tools
            assert time.monotonic() < deadline, (expected, tools)
            time.sleep(0.03)

    def invoke(name, schema, operation):
        call = str(uuid.uuid4())
        args = dict(callId=call, name=name, schemaId=schema,
                    arguments={'text': 'roundtrip', 'liveFixture': operation})
        value = command('call_session_tool', **args)
        assert value['isError'] is False and 'roundtrip' in value['text'], value
        assert command('get_session_tool_call', callId=call)['result'] == value
        command('call_session_tool', success=False, **args)

    echo = catalog(False)['echo']
    invoke('echo', echo, 'register')
    live = catalog(True)['live_echo']
    invoke('live_echo', live, 'echo')
    invoke('echo', echo, 'unregister')
    catalog(False)
    command('call_session_tool', callId=str(uuid.uuid4()), name='live_echo', schemaId=live,
            arguments={'text': 'stale'}, success=False)
    command('stop')
    assert proc.wait(timeout=10) == 0


if __name__ == '__main__':
    runtime, library = [str(Path(path).resolve(strict=True)) for path in sys.argv[1:]]
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(HOME=tmp, TMPDIR=tmp, PATH=os.environ['PATH'], RPI_PLUGIN_STUB_LIVE_FIXTURE='1',
                   RPI_CODING_AGENT_DIR=str(Path(tmp) / 'agent'))
        args = [runtime, '--mode', 'rpc', '--no-session', '--no-context-files', '--no-skills',
                '--no-prompt-templates', '--local-only', '--extension', library,
                '--tools', 'echo,live_echo', '--provider', 'anthropic', '--api-key', 'offline-fixture']
        with subprocess.Popen(args, cwd=tmp, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, encoding='utf-8') as proc:
            try:
                exercise(proc)
            finally:
                if proc.poll() is None:
                    proc.kill()
        print('PASS live registration, direct call, stored receipt, duplicate denial and removal')
