"""Compare identical GPUI test processes and peak RSS, never a user's profile.

Pass one or two desktop UI test executables. Time includes the test harness,
fixture setup and teardown. These are not per-frame or native startup timings.
"""
import argparse
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import tempfile
import time

CASES = {
    'clean_window': 'inspector_respects_drawer_overlay_and_immersive_mode',
    'composer_input': 'three_columns_route_input_replies_and_focus_independently',
    'long_history': 'transcript_search_keeps_far_matches_and_scrollback_virtualized',
    'streaming': 'collapsing_long_reasoning_during_streaming_reclaims_its_height',
    'legacy_panel': 'outlets_follow_registration_and_preference_snapshots',
    'extensions': 'all_outlets_mount_and_only_host_confirmation_edits',
    'fault': 'stale_or_unprivileged_offers_never_append',
}


def sample(executable, case):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder).resolve()
        env = {k: os.environ[k] for k in ('PATH', 'LANG', 'TMPDIR') if k in os.environ}
        for key in ['HOME', 'RPI_WORK_CONFIG_DIR', 'RPI_WORK_DATA_DIR', 'RPI_CODING_AGENT_DIR']:
            path = root / key
            path.mkdir(mode=0o700)
            env[key] = str(path)
        with tempfile.TemporaryFile() as output:
            start = time.perf_counter_ns()
            with subprocess.Popen([executable, case, '--test-threads=1'], env=env, cwd=root,
                                  stdin=subprocess.DEVNULL, stdout=output, stderr=output) as proc:
                _, status, usage = os.wait4(proc.pid, 0)
                proc.returncode = os.waitstatus_to_exitcode(status)
            elapsed = (time.perf_counter_ns() - start) / 1_000_000
            output.seek(0)
            report = output.read()
            if proc.returncode or b'test result: ok. 1 passed; 0 failed; 0 ignored;' not in report:
                raise RuntimeError(f'{case} was not run successfully: {report[-600:]!r}')
            return elapsed, usage.ru_maxrss / (1048576 if sys.platform == 'darwin' else 1024)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', nargs='+', type=Path)
    parser.add_argument('--runs', default=7, type=int)
    args = parser.parse_args()
    if len(args.binary) > 2 or not 3 <= args.runs <= 100:
        parser.error('Expected 1–2 UI test binaries and 3–100 measured runs.')
    binaries = [p.resolve(strict=True) for p in args.binary]
    results = {}
    for name, case in CASES.items():
        values = [[] for _ in binaries]
        for i in range(args.runs + 1):
            for idx in (range(len(binaries)) if i % 2 else reversed(range(len(binaries)))):
                data = sample(binaries[idx], case)
                if i:
                    values[idx].append(data)
        results[name] = [dict(median_ms=round(statistics.median(t), 2),
                              peak_rss_mib_median=round(statistics.median(m), 2),
                              samples_ms=[round(n, 2) for n in t])
                         for t, m in (zip(*group) for group in values)]
    print(json.dumps(results, indent=2))


if __name__ == '__main__':
    main()
