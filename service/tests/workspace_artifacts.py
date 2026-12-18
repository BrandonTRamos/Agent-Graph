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

    def verification_result(self):
        script = (HERE / 'artifacts.py').read_text().replace('/sdk/agent-graph-npm', str(self.sdk / 'agent-graph-npm'))
        result = subprocess.run([sys.executable, '-I', '-S', '-B', '-c', script, json.dumps(self.evidence)],
                                stdout=subprocess.PIPE, check=False)
        return result

    def verified(self):
        result = self.verification_result()
        return result.returncode == 0 and result.stdout == b'verified\n'

    def test_legacy_sdk_drift_has_a_distinct_blocking_result(self):
        self.assertTrue(self.verified())
        archive = next(p for p in self.sdk.rglob('*') if p.is_file())
        archive.write_bytes(b'changed export')
        self.assertEqual(self.verification_result().returncode, 2)
        archive.unlink()
        self.assertEqual(self.verification_result().returncode, 2)
        Path('.env').write_text('retain')
        self.assertEqual(self.verification_result().returncode, 1)

    def test_fingerprints_cover_all_ignored_files_without_sdk_access(self):
        def probe(roots, complete=True):
            result = subprocess.run([sys.executable, '-I', '-S', '-B', HERE / 'outputs.py',
                                     json.dumps([roots, complete])], stdout=subprocess.PIPE)
            if result.returncode == 0:
                return json.loads(result.stdout)

        roots = ['desktop/node_modules', 'target', 'desktop/dist']
        before = probe(roots)
        self.assertEqual(before[-1], 'absent')
        self.sdk.rename('.git/retired-sdk')
        self.assertEqual(probe(roots), before)
        self.assertIsNone(probe(['target']))
        self.assertIsNone(probe(['.git']))
        self.assertIsNone(probe(['../outside']))
        Path('target/link').symlink_to('../desktop')
        self.assertIsNone(probe(['target/link/absent'], False))
        self.assertIsNone(probe(roots))
        Path('target/link').unlink()
        before = probe(roots)
        path = Path('desktop/node_modules/fixture/long-dependency-module-name-0.js')
        times = path.stat()
        path.write_bytes(b'x' * times.st_size)
        os.utime(path, ns=(times.st_atime_ns, times.st_mtime_ns))
        self.assertNotEqual(probe(roots)[0], before[0])
        Path('.env').write_text('keep')
        self.assertIsNone(probe(roots))
        self.assertIsNotNone(probe(roots, False))

    def test_scoped_proof_checks_all_survivors_in_the_requested_root(self):
        self.evidence['verifyRoots'] = ['target/npm-cache']
        self.assertTrue(self.verified())
        Path('target/npm-cache/notes').write_text('keep')
        self.assertFalse(self.verified())
        self.evidence['verifyRoots'] = ['target']
        self.assertFalse(self.verified())

    def test_git_probe_tolerates_fsck_warnings_but_rejects_unreachable_work(self):
        def probe():
            with tempfile.TemporaryDirectory() as scratch:
                return subprocess.run(['sh', '-ec', (HERE / 'check.sh').read_text(),
                                       'check', 'finished', scratch], capture_output=True, check=True)

        # Preserve an old tree with a zero-padded mode in reachable history.
        blob = git('rev-parse', 'HEAD:.gitignore').decode().strip()
        tree = subprocess.check_output(['git', 'hash-object', '--literally', '-w', '-t', 'tree', '--stdin'],
                                       input=b'0100644 file\0' + bytes.fromhex(blob)).strip().decode()
        identity = ['-c', 'user.name=Test', '-c', 'user.email=test@example.org']
        old = git(*identity, 'commit-tree', tree, '-m', 'legacy').decode().strip()
        merged = git(*identity, 'commit-tree', 'HEAD^{tree}', '-p', 'HEAD', '-p', old,
                     '-m', 'retain old history').decode().strip()
        git('update-ref', 'HEAD', merged)
        check = subprocess.run(['git', 'fsck', '--no-progress', '--no-reflogs', '--unreachable'],
                               capture_output=True, check=True)
        self.assertIn(b'zeroPaddedFilemode', check.stderr)
        result = probe()
        self.assertEqual(result.stdout, b'ignored\n')
        self.assertEqual(result.stderr, b'')
        subprocess.check_output(['git', 'hash-object', '-w', '--stdin'], input=b'keep me')
        self.assertEqual(probe().stdout, b'unreachable\n')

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

    def test_log_rejects_extra_text_and_duplicate_arguments_inside_tool_window(self):
        logs = Path('target/npm-cache/_logs')
        logs.mkdir()
        start = time.time_ns() // 1_000_000
        time.sleep(.02)
        stamp = datetime.now(timezone.utc).strftime('%Y-%m-%dT%H_%M_%S_%f')[:-3]
        log = logs / (stamp + 'Z-debug-0.log')
        header = ('0 verbose cli /sdk/bin/node /sdk/bin/npm\n1 info using npm@11\n'
                  '2 verbose title npm ci\n')
        argv = ('3 verbose argv "--prefix" "desktop" "ci" "--offline" "--ignore-scripts" '
                '"--cache" "/workspace/target/npm-cache" "--no-fund" "--no-audit"\n')
        footer = '4 warn install-scripts first\n4 warn install-scripts second\n5 verbose exit 0\n6 info ok\n'
        for extra, tail in [('', ''), ('notes\n', ''), (argv, ''), ('3 verbose argv "other"\n', ''),
                            ('', '7 info extra\n'), ('', 'trailing data\n')]:
            log.write_text(header + argv + extra + footer + tail)
            self.evidence['installs'] = [[start, time.time_ns() // 1_000_000]]
            self.assertEqual(self.verified(), not (extra or tail))

    def test_dist_checks_grouped_sizes_and_hashed_media(self):
        start = time.time_ns() // 1_000_000
        time.sleep(.02)
        dist = Path('desktop/dist')
        assets = dist / 'assets'
        assets.mkdir(parents=True)
        (dist / 'index.html').write_text('index.html')
        (assets / 'bundle-01234567.js').write_bytes(b'x' * 1234560)
        (assets / 'icon-01234567.png').write_bytes(b'y' * 500)
        (assets / 'font-01234567.woff2').write_bytes(b'z' * 200)
        report = ('dist/index.html 0.01 kB\n'
                  'dist/assets/bundle-01234567.js  1,234.56 kB\n'
                  'dist/assets/icon-01234567.png   0.50 kB\n'
                  'dist/assets/font-01234567.woff2 0.20 kB')
        self.evidence.update(build=[start, time.time_ns() // 1_000_000], report=report)
        self.assertTrue(self.verified())
        for invalid in ['12,34.56', '1,234.58', '1,234.567', '1,,234.56']:
            self.evidence['report'] = report.replace('1,234.56', invalid)
            self.assertFalse(self.verified(), invalid)
        self.evidence['report'] = report.splitlines()[0] + '\n' + report
        self.assertFalse(self.verified())
        self.evidence['report'] = report.rsplit('\n', 1)[0]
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
    if len(sys.argv) in (2, 3):
        fixture(Path(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) == 3 else 5804)
    else:
        unittest.main()
