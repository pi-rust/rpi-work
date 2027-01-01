"""Write three deterministic, independent device plugin archives to a fresh directory."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

root = Path(__file__).resolve().parent
sdk = root.parents[1] / 'crates/foundation/work-plugin-api/sdk'
worker = (sdk / 'agent-services.mjs').read_text().replace('export ', '')
contracts = (root / 'desk/contracts.js').read_text()
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
for name in ('clean', 'count', 'desk'):
    base = root / name
    script = worker + '\n' + (contracts if name == 'desk' else '') + (base / 'main.js').read_text()
    files = {'plugin.json': (base / 'plugin.json').read_bytes(),
             'background/main.js': script.encode()}
    if name == 'desk':
        for file in ('panels/component.json', 'panels/client.json', 'panels/agents.html'):
            files[file] = (base / file).read_bytes()
        module = (sdk / 'work.mjs').read_text() + '\n' + contracts + (base / 'panel.mjs').read_text()
        files['panels/client/agents.mjs'] = module.encode()
    with tarfile.open(out / (name + '.tar'), 'x', format=tarfile.USTAR_FORMAT) as archive:
        for path, data in files.items():
            header = tarfile.TarInfo(path)
            header.size = len(data)
            archive.addfile(header, BytesIO(data))
