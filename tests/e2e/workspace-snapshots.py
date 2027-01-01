"""Run a real project write via a local model and inspect desktop session frames."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


class Model(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert self.path == '/v1/chat/completions'
        self.server.calls += 1
        peer_step = 4 if self.server.amend else 3
        if self.server.amend and self.server.calls == 2:
            assert data['messages'][-1]['role'] == 'tool'
            assert 'edit' in [tool['function']['name'] for tool in data['tools']]
            args = {'path':'second.txt', 'edits':[{'oldText':'second changed','newText':'second revised'}]}
            delta = {'tool_calls':[{'type':'function','index':0,'id':'workspace-amend-call',
                                    'function':{'name':'edit','arguments':json.dumps(args)}}]}
            reason = 'tool_calls'
        elif self.server.calls in (1, peer_step):
            peer = self.server.calls == peer_step
            assert ('workspace-peer-test' if peer else 'workspace-file-test') in str(data['messages'][-1])
            assert 'write' in [tool['function']['name'] for tool in data['tools']]
            args = {'path': 'README.md', 'content': 'peer changed\n' if peer else 'fixture changed\n'}
            delta = {'tool_calls': [{'type': 'function', 'index': 0, 'id': 'workspace-file-call',
                                     'function': {'name': 'write', 'arguments': json.dumps(args)}}]}
            if self.server.multi and not peer:
                delta['tool_calls'].append({'type':'function','index':1,'id':'workspace-second-call',
                    'function':{'name':'write','arguments':json.dumps({'path':'second.txt','content':'second changed\n'})}})
            reason = 'tool_calls'
        else:
            assert self.server.calls in (peer_step-1, peer_step+1) and data['messages'][-1]['role'] == 'tool'
            delta = {'content': 'fixture complete'}
            reason = 'stop'
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        for part, finish in [({'role': 'assistant'}, None), (delta, None), ({}, reason)]:
            event = {'id': 'fixture', 'object': 'chat.completion.chunk', 'model': 'fixture',
                     'choices': [{'index': 0, 'delta': part, 'finish_reason': finish}]}
            self.wfile.write(f'data: {json.dumps(event)}\n\n'.encode())
        self.wfile.write(b'data: [DONE]\n\n')


def verify(tests, runtime, multi=False, empty=False, planned=False, amend=False):
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(('127.0.0.1', 0), Model) as server:
        root = Path(temp).resolve()
        agent = root / 'agent'
        agent.mkdir()
        provider = {'api': 'openai-completions', 'baseUrl': f'http://127.0.0.1:{server.server_port}/v1',
                    'apiKey': 'fixture', 'models': [{'id': 'fixture', 'contextWindow': 131072, 'maxTokens': 512}]}
        (agent / 'models.json').write_text(json.dumps({'providers': {'fixture': provider}}))
        (agent / 'settings.json').write_text(json.dumps({'defaultProvider': 'fixture', 'defaultModel': 'fixture',
                                                        'retry': {'enabled': False}}))
        env = dict(PATH=os.environ['PATH'], HOME=str(root), TMPDIR=str(root), RPI_CODING_AGENT_DIR=str(agent),
                   RPI_WORK_CONFIG_DIR=str(root / 'config'), RPI_WORK_HOME=str(root / 'work'),
                   PROJECT_FIXTURE_RPI=str(Path(runtime).resolve(strict=True)), WORKSPACE_SNAPSHOT_FIXTURE=str(root))
        server.multi = multi
        server.amend = amend
        if amend:
            env['WORKSPACE_AMEND_FIXTURE']='1'
        if multi:
            env['WORKSPACE_MULTI_FIXTURE']='1'
        if empty:
            env['WORKSPACE_EMPTY_FIXTURE']='1'
        if planned:
            env['WORKSPACE_PLANNED_FIXTURE']='1'
        server.calls = 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            name = 'shell::desktop_plugins::ui::provider::review::snapshot::live_turn_snapshot'
            result = subprocess.run([Path(tests).resolve(strict=True), '--ignored', '--exact', name],
                                    cwd=root, env=env, timeout=70, text=True, stdout=subprocess.PIPE)
            print(result.stdout)
            result.check_returncode()
            assert '1 passed' in result.stdout and server.calls == (5 if amend else 4)
            assert (root / 'worker-project/README.md').read_bytes() == b'peer changed\n'
            if multi:
                assert (root / 'worker-project/second.txt').read_bytes() == (b'second revised\n' if amend else b'second changed\n')
        finally:
            server.shutdown()


if __name__ == '__main__':
    verify(*sys.argv[1:])
    verify(*sys.argv[1:], multi=True)
    verify(*sys.argv[1:], multi=True, empty=True)
    verify(*sys.argv[1:], multi=True, planned=True)
    verify(*sys.argv[1:], multi=True, planned=True, amend=True)
