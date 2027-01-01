"""Enable alert-only push on a signing checkout with a matching APNs profile."""

import argparse
from pathlib import Path
import plistlib

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('environment', choices=('development', 'production'))
args = parser.parse_args()
runner = Path(__file__).resolve().parent / 'Runner'
entitlements = runner / 'Runner.entitlements'
info = runner / 'Info.plist'
rights = plistlib.loads(entitlements.read_bytes())
settings = plistlib.loads(info.read_bytes())
rights['aps-environment'] = args.environment
settings['WorkRemotePush'] = True
for file, data in ((entitlements, rights), (info, settings)):
    file.write_bytes(plistlib.dumps(data, sort_keys=False))
