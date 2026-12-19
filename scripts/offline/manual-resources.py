"""Sample the transient cgroups of one external Linux Workflow exercise."""

import json
from pathlib import Path
import sys
import time


def read(path):
    try:
        return path.read_text().strip()
    except (FileNotFoundError, ProcessLookupError):
        # Workers can exit between discovery and the next counter read.
        return ''


def descendants(proc):
    for task in (proc / 'task').glob('*/children'):
        for pid in read(task).split():
            child = Path('/proc', pid)
            yield child
            yield from descendants(child)


def scope(proc):
    for line in read(proc / 'cgroup').splitlines():
        if line.startswith('0::/'):
            return Path('/sys/fs/cgroup' + line[3:])
    return None


def sample(root):
    parent = scope(root)
    if not parent:
        sys.exit('Expected a live process with a unified cgroup')
    observed = {}
    while root.exists():
        for child in descendants(root):
            if read(child / 'comm') not in ('bwrap', 'systemd-run', 'python3'):
                continue
            group = scope(child)
            if group and group != parent and group.suffix == '.scope':
                observed.setdefault(group, {})
        for group, counters in observed.items():
            if not group.exists():
                continue
            current = {field: read(group / field) for field in
                       ('memory.peak', 'pids.peak', 'cpu.max', 'memory.max', 'pids.max', 'memory.swap.max')}
            cpu = dict(row.split() for row in read(group / 'cpu.stat').splitlines())
            if all(current.values()) and 'usage_usec' in cpu:
                counters.update(current, usage_usec=int(cpu['usage_usec']))
        time.sleep(1)
    for group, counters in observed.items():
        print(json.dumps(dict(scope=group.name, **counters)))
    if not observed or not all(observed.values()):
        sys.exit('Missing test resource samples')
    if any('populated 1' in read(group / 'cgroup.events') for group in observed):
        sys.exit('A test scope still has live processes')


if __name__ == '__main__':
    if len(sys.argv) != 2 or not sys.argv[1].isdecimal():
        sys.exit('Usage: python3 -IB scripts/offline/manual-resources.py FLOCK_PID')
    sample(Path('/proc', sys.argv[1]))
