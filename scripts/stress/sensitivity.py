"""Exercise the common runner on a dropped Watch event and a corrected commit."""
import json
import os
from pathlib import Path
import subprocess
import tempfile


def git(*args):
    subprocess.run(['git', '-c', 'user.name=Test', '-c', 'user.email=stress@example.org', *args],
                   cwd=repo, env=env, check=True, timeout=30, capture_output=True)


def exercise(expected):
    child = subprocess.run(['node', 'scripts/feature-tests.mjs', '--local', 'stress', 'fixed'],
                           cwd=repo, env=env, capture_output=True, text=True, timeout=930)
    assert child.returncode == expected, child.returncode
    lines = child.stdout.splitlines()
    assert any(line.startswith('Verified ') for line in lines)
    assert any(line.startswith('REPAIR stress ') for line in lines) == (expected == 42)
    path = Path(next(line[9:] for line in lines if line.startswith('Evidence ')))
    assert path.parent == root
    group, = json.loads(path.read_bytes())['groups']
    row, = group['schedules']
    assert row['failures'] == (['slow watch'] * 3 if expected else [])
    print('Dropped event' if expected else 'Corrected', child.returncode, group['durationMs'], 'ms')


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit(78)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        repo = root / 'repo'
        env = dict(os.environ, TMPDIR=tmp, CARGO_TARGET_DIR=os.environ.get('STRESS_PRIVATE_TARGET', str(root / 'target')),
                   GIT_CONFIG_GLOBAL='/dev/null', GIT_CONFIG_NOSYSTEM='1')
        repo.mkdir()
        git('clone', '-q', '--local', '--no-hardlinks', '--template=', str(Path.cwd()), '.')
        git('remote', 'remove', 'origin')
        worker = repo / 'scripts/stress/run.py'
        original = worker.read_text()
        drain = "        trace.append('drain')"
        assert original.count(drain) == 1
        worker.write_text(original.replace(drain, drain + '\n        events.pop(0)'))
        git('commit', '-qam', 'Drop one buffered Watch event')
        exercise(42)
        worker.write_text(original)
        git('commit', '-qam', 'Restore complete Watch stream')
        exercise(0)
