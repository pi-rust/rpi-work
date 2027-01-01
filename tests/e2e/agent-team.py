"""Two node requests must arrive together. No call can leave the loopback fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from threading import Barrier, Thread


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        prompt = data['messages'][-1]['content']
        self.server.calls.append(prompt)
        if prompt == 'cancel':
            return
        assert self.path == '/v1/chat/completions' and prompt in ('author', 'critic')
        assert data['max_completion_tokens'] == 1024 and 'tools' not in data
        self.server.parallel.wait(timeout=5)
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        for chunk in [dict(choices=[dict(delta=dict(content=prompt, reasoning_content='omitted'))]),
                      dict(choices=[dict(delta=dict(content=' 已完成'))], usage=dict(prompt_tokens=12, completion_tokens=2))]:
            self.wfile.write(('data: ' + json.dumps(chunk) + '\n\n').encode())
        self.wfile.write(b'data: [DONE]\n\n')


def main(cli, harness):
    src = Path(__file__).resolve().parents[2] / 'examples/work-plugin-agent-team'
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1', 0), Provider) as server:
        server.calls = []
        server.parallel = Barrier(2)
        base = Path(tmp).resolve()
        env = dict(PATH=os.environ['PATH'], TMPDIR=str(base), WORK_TEAM_FIXTURE=str(base))
        for key, name in [('HOME', 'home'), ('RPI_WORK_CONFIG_DIR', 'config'),
                          ('RPI_WORK_DATA_DIR', 'data'), ('RPI_CODING_AGENT_DIR', 'agent')]:
            (base / name).mkdir(mode=0o700)
            env[key] = str(base / name)
        (base / 'project').mkdir()
        provider = dict(api='openai-completions', baseUrl=f'http://127.0.0.1:{server.server_port}/v1',
                        apiKey='example-test-key', models=[dict(id='text', reasoning=True, input=['text'],
                        contextWindow=16384, maxTokens=2048, cost=dict(input=1, output=2))])
        (base / 'agent/models.json').write_text(json.dumps(dict(providers=dict(fixture=provider))))
        archive = base / 'team.tar'
        with tarfile.open(archive, 'x', format=tarfile.USTAR_FORMAT) as tar:
            for name in ['plugin.json', 'panels/component.json', 'panels/team.html']:
                data = (src / name).read_bytes()
                if name == 'plugin.json':
                    plugin = json.loads(data)
                    plugin['engines']['work'] = '*'  # This temporary development build only.
                    data = json.dumps(plugin).encode()
                header = tarfile.TarInfo(name)
                header.size = len(data)
                tar.addfile(header, io.BytesIO(data))
        args = [cli, 'install', archive]
        for grant in ['stream', 'read', 'cancel']:
            args.extend(['--grant-panel', 'desktop.models.' + grant])
        denied = subprocess.run(args, cwd=base, env=env, timeout=20, capture_output=True)
        assert denied.returncode > 0 and not (base / 'config/gpui-plugin-archives-v2.json').exists()
        subprocess.run([*args, '--grant-panel', 'desktop.models.capabilities'], cwd=base, env=env, check=True, timeout=20)
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            test = 'data::plugin_sessions::models::team_test::live_agent_team'
            result = subprocess.run([harness, '--ignored', '--exact', test, '--nocapture'], cwd=base, env=env,
                                    text=True, timeout=30, stdout=subprocess.PIPE)
            print(result.stdout)
            assert result.returncode == 0 and '1 passed; 0 failed' in result.stdout
            assert sorted(server.calls) in (['author', 'critic'], ['author', 'cancel', 'critic'])
        finally:
            server.shutdown()
            thread.join()


if __name__ == '__main__':
    main(*sys.argv[1:])
