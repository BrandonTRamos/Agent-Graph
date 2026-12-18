"""Offline fixture for the service and the fixed sandbox verifier."""
import base64
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent.parent / 'src/workspace'


def git(*args):
    return subprocess.check_output(['git', *args])


def fixture(sdk, count):
    sdk.mkdir(exist_ok=True, mode=0o700)
    Path('.gitignore').write_text('node_modules/\n/target/\ndesktop/dist/\n.env\n')
    folder = Path('desktop/node_modules/fixture')
    folder.mkdir(parents=True)
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode='w:gz') as archive:
        for i in range(count):
            name = f'long-dependency-module-name-{i}.js'
            data = b'export default true;'
            member = tarfile.TarInfo('package/' + name)
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))
            (folder / name).write_bytes(data)
    data = buffer.getvalue()
    digest = hashlib.sha512(data).digest()
    key = digest.hex()
    for root in [sdk / 'agent-graph-npm', Path('target/npm-cache')]:
        file = root / '_cacache/content-v2/sha512' / key[:2] / key[2:4] / key[4:]
        file.parent.mkdir(parents=True)
        file.write_bytes(data)
    meta = {'integrity': 'sha512-' + base64.b64encode(digest).decode()}
    lock = dict(name='test', lockfileVersion=3, requires=True, packages={'node_modules/fixture': meta})
    for file in [Path('desktop/package-lock.json'), folder.parent / '.package-lock.json']:
        file.write_text(json.dumps(lock, indent=2) + '\n')
    git('add', '.gitignore', 'desktop/package-lock.json')
    git('-c', 'user.name=Test', '-c', 'user.email=test@example.org', 'commit', '-m', 'fixture')


class Cleanup(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(temp.name)
        git('init', '--template=', '-b', 'main')
        self.sdk = Path(temp.name) / '.git/sdk'
        fixture(self.sdk, 10)
        self.evidence = {'windows': [], 'installs': []}

    def verified(self):
        script = (HERE / 'artifacts.py').read_text().replace('/sdk/agent-graph-npm', str(self.sdk / 'agent-graph-npm'))
        result = subprocess.run([sys.executable, '-I', '-S', '-B', '-c', script, json.dumps(self.evidence)],
                                stdout=subprocess.PIPE, check=False)
        return result.returncode == 0 and result.stdout == b'verified\n'

    def test_reject_changes_inside_and_outside_generated_directories(self):
        self.assertTrue(self.verified())
        for name in ['.env', 'target/notes', 'target/npm-cache/key', 'desktop/node_modules/fixture/notes',
                     'desktop/node_modules/fixture/unusual\nname', 'desktop/node_modules/fixture/.git/config']:
            path = Path(name)
            path.parent.mkdir(exist_ok=True)
            path.write_text('private')
            self.assertFalse(self.verified(), name)
            path.unlink()
        link = Path('desktop/node_modules/fixture/linked')
        link.symlink_to('/etc')
        self.assertFalse(self.verified())
        link.unlink()
        path = Path('desktop/node_modules/fixture/long-dependency-module-name-9.js')
        path.write_text('modified')
        self.assertFalse(self.verified())

    def test_six_logs_require_their_own_tool_or_build_intervals(self):
        logs = Path('target/npm-cache/_logs')
        logs.mkdir()
        for kind in ['installs', 'windows'] * 3:
            time.sleep(.025)
            start = time.time_ns() // 1_000_000
            time.sleep(.015)
            stamp = datetime.now(timezone.utc).strftime('%Y-%m-%dT%H_%M_%S_%f')[:-3]
            path = logs / (stamp + 'Z-debug-0.log')
            option = '"--ignore-scripts" ' if kind == 'installs' else ''
            path.write_text('0 verbose cli /sdk/bin/node /sdk/bin/npm\n1 info using npm@11\n'
                            '7 verbose title npm ci\n8 verbose argv "--prefix" "desktop" "ci" "--offline" '
                            + option + '"--cache" "/workspace/./target/npm-cache" "--no-fund" "--no-audit"\n')
            self.evidence[kind].append([start, time.time_ns() // 1_000_000])
        self.assertTrue(self.verified())
        first = self.evidence['installs'].pop(0)
        self.assertFalse(self.verified())
        self.evidence['windows'].append(first)
        self.assertFalse(self.verified())
        self.evidence['installs'].append(first)
        self.assertTrue(self.verified())
        path.write_text(path.read_text() + 'user data')
        self.assertFalse(self.verified())

    def test_dist_requires_report_and_unchanged_files(self):
        start = time.time_ns() // 1_000_000
        time.sleep(.02)
        dist = Path('desktop/dist')
        (dist / 'assets').mkdir(parents=True)
        (dist / 'index.html').write_text('index.html')
        js = dist / 'assets/index-01234567.js'
        js.write_text('x' * 1000)
        self.evidence.update(build=[start, time.time_ns() // 1_000_000],
                             report='dist/index.html 0.01 kB\ndist/assets/index-01234567.js 1.00 kB')
        self.assertTrue(self.verified())
        js.write_text('y' * 1000)
        self.assertFalse(self.verified())


if __name__ == '__main__':
    if len(sys.argv) == 2:
        fixture(Path(sys.argv[1]), 5804)
    else:
        unittest.main()
