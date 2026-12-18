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


def fingerprint(root, ignored):
    # Reject symlink ancestors even when the final directory is absent.
    check(not root.is_absolute() and root.parts and '..' not in root.parts)
    check('.git' not in root.parts and root.absolute() == root.resolve())
    try:
        root.lstat()
    except FileNotFoundError:
        return 'absent'
    digest = hashlib.sha256()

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
    return digest.hexdigest()


def inspect(roots, complete):
    data = subprocess.check_output([
        'git', '--no-optional-locks', '-c', 'core.hooksPath=/dev/null',
        '-c', 'core.fsmonitor=false', 'ls-files', '--others', '--ignored', '--exclude-standard', '-z'])
    ignored = {Path(os.fsdecode(p)) for p in data.split(b'\0') if p}
    result = [fingerprint(Path(root), ignored) for root in roots]
    check(not complete or not ignored)
    return result


if __name__ == '__main__':
    try:
        print(json.dumps(inspect(*json.loads(sys.argv[1]))))
    except Exception:
        sys.exit(1)
