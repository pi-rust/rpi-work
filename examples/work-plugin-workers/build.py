"""Build two deterministic, independent USTARs using only the standard library."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

root = Path(__file__).resolve().parent
sdk = root.parents[1] / 'crates/foundation/work-plugin-api/sdk/work.mjs'
for name in ['counter', 'monitor']:
    base = root / name
    files = ['plugin.json', 'background/main.js']
    if name == 'monitor':
        files += ['panels/component.json', 'panels/client.json', 'panels/monitor.html', 'panels/client/monitor.mjs']
    with tarfile.open(Path(sys.argv[1]) / (name + '.tar'), 'x', format=tarfile.USTAR_FORMAT) as tar:
        for path in files:
            data = (sdk.read_bytes() + b'\n' + (base / 'monitor.mjs').read_bytes()
                    if path.endswith('.mjs') else (base / path).read_bytes())
            header = tarfile.TarInfo(path)
            header.size = len(data)
            tar.addfile(header, BytesIO(data))
