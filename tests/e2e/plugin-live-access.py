"""Exercise exact resource permissions and persisted session reopen without model traffic."""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading


def check(runtime, plugin, root, mode, previous=None):
    profile = root / f'{mode}.json'
    tools = {'mode': mode}
    if mode == 'only':
        tools['names'] = ['read']
    profile.write_text(json.dumps({'version': 1, 'extensions': [str(plugin)], 'tools': tools}))
    sid = 'live-grants-' + mode
    env = dict(PATH=os.environ['PATH'], HOME=str(root), TMPDIR=str(root),
               RPI_CODING_AGENT_DIR=str(root / 'agent'), RPI_CODING_AGENT_SESSION_DIR=str(root / 'sessions'))
    cmd = [runtime, '--mode', 'rpc', '--resource-config', profile, '--offline',
           '--session-id', sid, '--provider', 'fixture', '--model', 'offline']
    with subprocess.Popen(cmd, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True) as proc:
        responses = queue.Queue()

        def collect():
            for line in proc.stdout:
                responses.put(json.loads(line))
            responses.put(None)

        threading.Thread(target=collect, daemon=True).start()

        def request(kind, success=True, **args):
            print(json.dumps(dict(type=kind, id=kind, **args)), file=proc.stdin, flush=True)
            while True:
                msg = responses.get(timeout=10)
                assert msg is not None, proc.stderr.read()
                if msg.get('id') == kind:
                    assert msg['success'] == success, msg
                    return msg.get('data')

        try:
            ready = responses.get(timeout=12)
            assert ready and ready['type'] == 'ready', proc.stderr.read()
            snapshot = request('get_resource_state')
            assert 'work_text_count' not in snapshot['registeredTools']
            assert not request('get_available_tools')['toolsEditable']
            assert snapshot['liveToolReview'] == (mode == 'default')
            scope = dict(hostId=snapshot['hostId'], sessionId=sid)
            if mode == 'default':
                access = request('get_live_tool_access', **scope)
                entry, = access['requests']
                assert entry['name'] == 'work_text_count' and not entry['allowed'] and not entry['registered']
                if previous:
                    assert previous['hostId'] != scope['hostId']
                    request('set_live_tool_access', False, **previous)
                scope['change'] = dict(ownerId=entry['ownerId'], names=[entry['name']],
                                       expectedRevision=access['revision'], allow=True)
                assert request('set_live_tool_access', **scope)['requests'][0]['allowed']
            else:
                assert 'set_live_tool_access' not in ready['supportedCommands']
                request('get_live_tool_access', False, **scope)
                request('set_live_tool_access', False, **scope)
                assert snapshot['modelEffectiveTools'] == tools.get('names', [])
            request('stop')
            assert proc.wait(timeout=10) == 0
            return scope
        finally:
            if proc.poll() is None:
                proc.kill()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('runtime', 'plugin'):
        parser.add_argument(name, type=lambda path: Path(path).resolve(strict=True))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        (root / 'agent').mkdir()
        (root / 'agent/models.json').write_text(json.dumps({'providers': {'fixture': {
            'api': 'openai-completions', 'baseUrl': 'http://127.0.0.1:1/v1', 'apiKey': 'fixture',
            'models': [{'id': 'offline', 'name': 'offline'}]}}}))
        for mode in ['only', 'none']:
            check(args.runtime, args.plugin, root, mode)
        prior = check(args.runtime, args.plugin, root, 'default')
        check(args.runtime, args.plugin, root, 'default', prior)
        print('PASS exact only/none sealed, default denied and grant dropped on reopen')
