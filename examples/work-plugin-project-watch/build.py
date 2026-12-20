"""Build the panel-free example using stable USTAR headers."""
from io import BytesIO
from pathlib import Path
import sys
import tarfile

base = Path(__file__).resolve().parent
with tarfile.open(sys.argv[1], 'x', format=tarfile.USTAR_FORMAT) as archive:
    for name in ['plugin.json', 'background/project.js']:
        data = (base / name).read_bytes()
        entry = tarfile.TarInfo(name)
        entry.size = len(data)
        archive.addfile(entry, BytesIO(data))
