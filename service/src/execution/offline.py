"""Host-only image receipt. Embedded in the service, never imported from a Run."""
import hashlib
import os
from pathlib import Path
import stat
import sys


def receipt(*trees):
    result = hashlib.sha256(b"agent-graph-linux-v1")
    for root in trees:
        for folder, dirs, files in os.walk(root, onerror=fail):
            dirs.sort()
            for name in sorted(dirs + files):
                path = Path(folder, name)
                mode = path.lstat().st_mode
                result.update(os.fsencode(path.relative_to(root)) + b'\0' + mode.to_bytes(4))
                if stat.S_ISREG(mode):
                    with path.open('rb') as stream:
                        result.update(hashlib.file_digest(stream, "sha256").digest())
                elif stat.S_ISLNK(mode):
                    result.update(os.fsencode(path.readlink()) + b'\0')
                elif not stat.S_ISDIR(mode):
                    raise ValueError()
        result.update(b'\0')
    return result.hexdigest()


def fail(*args):
    print('SETUP Restage and verify the private offline Linux image and project SDK.', flush=True)
    sys.exit(78)


if __name__ == '__main__':
    try:
        _, expected, image, sdk, *args = sys.argv
        unified = next(line[3:] for line in Path('/proc/self/cgroup').read_text().splitlines()
                       if line.startswith('0::/'))
        scope = Path('/sys/fs/cgroup' + unified)
        quota, period = map(int, (scope / 'cpu.max').read_text().split())
        if (quota > 8 * period or int((scope / 'pids.max').read_text()) > 2048 or
                int((scope / 'memory.max').read_text()) > 32 << 30 or
                int((scope / 'memory.swap.max').read_text()) != 0):
            fail()
        paths = [Path('/proc/self/fd', fd) for fd in (image, sdk)]
        if receipt(*paths) != expected:
            fail()
        os.execv('/usr/bin/bwrap', ['bwrap', *args])
    except Exception:
        fail()
