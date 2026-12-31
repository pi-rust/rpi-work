"""Run on macOS or Linux with the ui-tests binary, rpi executable and rpi-goal dynamic library, in that order.
Add --start-turns to test atomic start, native retry and a 100-turn budget."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import time


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers['Content-Length']))
        self.server.calls += 1
        turn = self.server.calls
        if self.server.failure and turn == 1:
            self.send_error(503 if self.server.failure == 'retry' else 400, 'fixture error')
            return
        if self.server.failure == 'wait':
            time.sleep(0.2)  # Allow the resume acknowledgement to precede settlement.
        if turn > self.server.limit:
            self.send_error(400, 'Turn limit exceeded')
            return
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        for delta, finish in [({'role': 'assistant', 'content': f'step {turn}'}, None), ({}, 'stop')]:
            chunk = {'id': f'test-{turn}', 'object': 'chat.completion.chunk', 'model': 'test',
                     'created': int(time.time()), 'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]}
            self.wfile.write(f'data: {json.dumps(chunk)}\n\n'.encode())
        self.wfile.write(b'data: [DONE]\n\n')


def verify(test, runtime, extension, limit, atomic, failure=None):
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as server:
        root = Path(tmp).resolve()
        agent = root / 'agent'
        agent.mkdir()
        # LocalWorkspace probes capabilities and enumerates resources before
        # launching RPC. Load the supplied test extension only for that session.
        launcher = root / 'rpi'
        launcher.write_text('''#!/bin/sh
if [ "$1" = --mode ] && [ "$2" = rpc ]; then
    set -- "$@" --extension "$FIXTURE_GOAL"
fi
exec "$FIXTURE_RPI" "$@"
''')
        launcher.chmod(0o700)
        server.failure = failure
        server.limit = limit
        server.calls = 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        provider = {'api': 'openai-completions', 'baseUrl': f'http://127.0.0.1:{server.server_port}/v1',
                    'apiKey': 'fixture', 'models': [{'id': 'test', 'contextWindow': 131072, 'maxTokens': 512}]}
        (agent / 'models.json').write_text(json.dumps({'providers': {'fixture': provider}}))
        (agent / 'settings.json').write_text(json.dumps({
            'defaultProvider': 'fixture', 'defaultModel': 'test', 'retry': {'enabled': failure == 'retry', 'maxRetries': 2, 'baseDelayMs': 100},
        }))
        env = dict(PATH=os.environ['PATH'], HOME=str(root), TMPDIR=str(root), RPI_WORK_HOME=str(root / 'work'),
                   RPI_WORK_CONFIG_DIR=str(root / 'config'), RPI_CODING_AGENT_DIR=str(agent),
                   PROJECT_FIXTURE_RPI=str(launcher), FIXTURE_RPI=str(runtime), FIXTURE_GOAL=str(extension),
                   FIXTURE_TURNS=str(limit))
        if failure == 'wait':
            env['FIXTURE_PROVIDER_WAIT'] = '1'
        if atomic:
            env['FIXTURE_START_TURNS'] = '1'
        name = 'shell::goal::dialog::tests::live_goal_turn_limit'
        result = subprocess.run([test, name, '--ignored', '--exact'], cwd=root, env=env, timeout=65,
                                stdout=subprocess.PIPE, text=True)
        print(result.stdout)
        result.check_returncode()
        server.shutdown()
        assert '1 passed' in result.stdout and server.calls == limit, server.calls
        if atomic:
            # Only inspect this fixture's isolated branch. A later correction
            # would leave an initial unbounded checkpoint in the journal.
            entries = (json.loads(line) for path in root.rglob('*.jsonl')
                       if not path.name.endswith('.progress.jsonl')
                       for line in path.read_text().splitlines() if line.strip())
            first = next(entry['data']['active'] for entry in entries
                         if entry.get('customType') == 'goal-state' and entry['data'].get('active'))
            assert first['maxTurns'] == limit and first['turnsUsed'] == 0


if __name__ == '__main__':
    atomic = sys.argv[-1] == '--start-turns'
    paths = [Path(arg).resolve(strict=True) for arg in (sys.argv[1:-1] if atomic else sys.argv[1:])]
    for limit in (1, 2):
        verify(*paths, limit, atomic)
    verify(*paths, 2, atomic, 'wait')
    if atomic:
        verify(*paths, 4, atomic, 'retry')
        verify(*paths, 100, atomic)
