"""Fingerprint declared output trees inside a fresh, read-only sandbox."""
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys


def check(ok):
    if not ok:
        raise ValueError('unsafe output tree')


def newly_created(entries, start, end):
    # A touch or chmod changes ctime on an old draft. Require birth time too.
    # GNU stat reports zero if the filesystem does not supply birth times.
    if start <= 0 or end < start or any(not start <= change <= end for _, change in entries):
        return False
    try:
        for offset in range(0, len(entries), 24):
            batch = entries[offset:offset + 24]
            data = subprocess.check_output(
                ['/usr/bin/stat', '--printf=%.9W\n', '--', *(path for path, _ in batch)],
                env={'LC_ALL': 'C'}, stderr=subprocess.DEVNULL)
            stamps = data.splitlines()
            if len(stamps) != len(batch):
                return False
            for stamp in stamps:
                seconds, fraction = stamp.split(b'.')
                born = int(seconds) * 1000 + int(fraction[:3])
                if len(fraction) != 9 or not start <= born <= end:
                    return False
    except (OSError, subprocess.CalledProcessError, ValueError):
        return False
    return True


def fingerprint(root, ignored, window):
    # Reject symlink ancestors even when the final directory is absent.
    check(not root.is_absolute() and root.parts and '..' not in root.parts)
    check('.git' not in root.parts and root.absolute() == root.resolve())
    try:
        root.lstat()
    except FileNotFoundError:
        return 'absent'
    digest = hashlib.sha256()
    entries = []

    def visit(path):
        meta = path.lstat()
        check(path.name != '.git' and meta.st_dev == root_device)
        digest.update(json.dumps([str(path), meta.st_ino, meta.st_mode, meta.st_size,
                                  meta.st_ctime_ns, meta.st_mtime_ns]).encode() + b'\0')
        if stat.S_ISDIR(meta.st_mode):
            for child in sorted(path.iterdir()):
                visit(child)
        else:
            check(path != root and path in ignored)
            ignored.remove(path)
            if window:
                entries.append((path, meta.st_ctime_ns // 1_000_000))
            if stat.S_ISLNK(meta.st_mode):
                target = os.readlink(path)
                check(not os.path.isabs(target) and path.resolve(strict=True).is_relative_to(root.absolute()))
                digest.update(hashlib.sha256(os.fsencode(target)).digest())
            else:
                check(stat.S_ISREG(meta.st_mode))
                with path.open('rb') as stream:
                    digest.update(hashlib.file_digest(stream, 'sha256').digest())
        check(path.lstat().st_ctime_ns == meta.st_ctime_ns)

    root_device = Path.cwd().stat().st_dev
    visit(root)
    if window and not newly_created(entries, *window):
        # Pin even unproven contents against later edits. The Host will
        # require independent evidence for any surviving older files.
        return 'unverified:' + digest.hexdigest()
    return digest.hexdigest()


def inspect(roots, complete, refresh=None):
    data = subprocess.check_output([
        'git', '--no-optional-locks', '-c', 'core.hooksPath=/dev/null',
        '-c', 'core.fsmonitor=false', 'ls-files', '--others', '--ignored', '--exclude-standard', '-z'])
    ignored = {Path(os.fsdecode(p)) for p in data.split(b'\0') if p}
    changed, start, end = refresh or ([], None, None)
    result = [fingerprint(Path(root), ignored, (start, end) if root in changed else None)
              for root in roots]
    check(not complete or not ignored)
    return result


if __name__ == '__main__':
    try:
        print(json.dumps(inspect(*json.loads(sys.argv[1]))))
    except Exception:
        sys.exit(1)
