"""Offline plugin authoring via the trusted checkout's Node CLI. Python 3.10+."""
from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess

_SDK = Path(__file__).resolve().parent
_ROOT = _SDK.parents[3]
_CLI = _SDK / 'dev.mjs'
_SIGNER = _ROOT / 'scripts' / 'ci' / 'plugin-sign.mjs'
# Match dev/checks.mjs and the publisher's lowercase SHA-256 format.
_MAX_HOSTS = 8
_DIGEST = re.compile('[a-f0-9]{64}')


class ReviewError(ValueError):
    """The build, inspection or signing handoff could not be verified."""


def _run(command: str, path: Path, args: list[str]) -> dict:
    # Run only the trusted SDK, never commands or hooks supplied by the package.
    try:
        result = subprocess.run(['node', str(_CLI), command, str(path.absolute()), *args],
                                cwd=_ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, check=False)
        data = json.loads(result.stdout)
    except (OSError, ValueError):
        raise ReviewError('inspector_unavailable') from None
    if not isinstance(data, dict) or any(not isinstance(data.get(k), str) or not data[k]
                                        for k in ('plugin', 'version', 'sha256')):
        raise ReviewError('invalid_report')
    if not _DIGEST.fullmatch(data['sha256']):
        raise ReviewError('invalid_digest')
    if command == 'audit':
        state = data.get('status')
        if (state not in ('checked', 'review', 'blocked') or data.get('schema') != 1
                or data.get('passed') is not (state == 'checked')
                or result.returncode != int(state != 'checked')):
            raise ReviewError('invalid_audit')
    elif result.returncode:
        raise ReviewError('pack_failed')
    return data


@dataclass(frozen=True)
class Package:
    """Archive identity from the native inspector. This grants no execution rights."""
    plugin: str
    version: str
    sha256: str


def pack(source: Path, output: Path, *, host: str) -> Package:
    """Validate the source directory and write a new USTAR outside it, without overwrite."""
    data = _run('pack', source, ['--host', host, '--out', str(output.absolute())])
    return Package(data['plugin'], data['version'], data['sha256'])


def audit(archive: Path, *, host: str, against: tuple[str, ...] = (),
          previous: Path | None = None, previous_host: str | None = None,
          screenshots: Path | None = None) -> dict:
    """Return the CLI audit, including review and blocked outcomes. Reject invalid input."""
    if len(against) >= _MAX_HOSTS or (previous_host is not None and previous is None):
        raise ReviewError('invalid_options')
    args = ['--host', host]
    for value in against:
        args.extend(['--against', value])
    if previous is not None:
        args.extend(['--previous', str(previous.absolute())])
    if previous_host is not None:
        args.extend(['--previous-host', previous_host])
    if screenshots is not None:
        args.extend(['--screenshots', str(screenshots.absolute())])
    return _run('audit', archive, args)


def signing_args(archive: Path, *, host: str, approved_sha256: str) -> tuple[str, ...]:
    """Reinspect an explicitly reviewed TAR and prepare argv only. Never handles keys.

    Use the digest independently approved by the reviewer. Verify the signer's returned
    identity and digest again before use. Paths can change after this check.
    """
    if not _DIGEST.fullmatch(approved_sha256) or not archive.is_file() or archive.is_symlink():
        raise ReviewError('invalid_approval')
    data = audit(archive, host=host)
    if data['sha256'] != approved_sha256 or data['status'] == 'blocked':
        raise ReviewError('archive_changed_or_blocked')
    return 'node', str(_SIGNER), data['plugin'], data['version'], str(archive.absolute())
