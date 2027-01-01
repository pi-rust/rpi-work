"""Offline Python authoring, native inspector and argument-only publisher handoff."""
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'crates/foundation/work-plugin-api/sdk'))
from work_plugin import ReviewError, audit, pack, signing_args


def rejected(fn):
    try:
        fn()
    except ReviewError:
        return
    raise AssertionError('expected refusal')


with TemporaryDirectory() as temp:
    folder = Path(temp)
    plugin = folder / 'example with spaces'
    plugin.mkdir()
    manifest = plugin / 'plugin.json'
    identity = 'example.offline'
    host = '0.1.94'
    doc = dict(id=identity, name='Local example', version='1.0.0', schemaVersion=2,
               engines={'work': '>=0.1.94, <0.2.0'}, contributions=[dict(
                   id='card', type='ui', slot='home.cards', title='Card', text='Local')])
    manifest.write_text(json.dumps(doc), encoding='utf8')
    output = folder / 'example offline.tar'
    package = pack(plugin, output, host=host)
    assert package.plugin == identity and package.sha256 == sha256(output.read_bytes()).hexdigest()
    rejected(lambda: pack(plugin, output, host=host))
    rejected(lambda: pack(plugin, plugin / 'self.tar', host=host))
    assert not (plugin / 'self.tar').exists()
    report = audit(output, host=host, against=('0.1.93',))
    assert report['status'] == 'blocked' and report['errors'] == ['host']
    report = audit(output, host=host)
    assert report['status'] == 'review' and 'missingScreenshots' in report['manual']
    args = signing_args(output, host=host, approved_sha256=package.sha256)
    assert args == ('node', str(ROOT / 'scripts/ci/plugin-sign.mjs'), identity, '1.0.0', str(output))
    rejected(lambda: signing_args(output, host=host, approved_sha256='0'*64))
    rejected(lambda: audit(output, host=host, previous_host=host))
    doc['version'] = '1.1.0'
    manifest.write_text(json.dumps(doc), encoding='utf8')
    new = folder / 'update.tar'
    pack(plugin, new, host=host)
    assert audit(new, host=host, previous=output)['baseline']['sha256'] == package.sha256
    rejected(lambda: signing_args(new, host=host, approved_sha256=package.sha256))
    new.write_bytes(b'private malformed input')
    rejected(lambda: audit(new, host=host))
print('Python SDK · pack, overwrite denial, review, host refusal, migration, changed digest and invalid archive passed')
