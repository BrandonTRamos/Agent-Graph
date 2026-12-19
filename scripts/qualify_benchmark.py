"""Run the fixed ten-trial qualification on trusted, committed Linux source."""
import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


def trial(image, target, head, destination):
    with tempfile.TemporaryDirectory() as scratch:
        repo = Path(scratch) / "repo"
        subprocess.run(["git", "clone", "-q", "--no-hardlinks", "--template=", ".", repo],
                       check=True, timeout=60)
        subprocess.run(["git", "remote", "remove", "origin"], cwd=repo, check=True)
        # The report is normally private tmpfs state. Export only the verified
        # benchmark group, never the merged WebDriver diagnostics.
        start = time.monotonic()
        result = subprocess.run([
            "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", image, "/", "--dev", "/dev", "--proc", "/proc",
            "--tmpfs", "/tmp", "--dir", "/tmp/home", "--dir", "/tmp/.X11-unix",
            "--ro-bind", repo, "/tmp/repo", "--ro-bind", target, "/tmp/target",
            "--ro-bind", shutil.which("node"), "/tmp/bin/node", "--clearenv",
            "--setenv", "PATH", "/tmp/bin:/usr/bin:/bin", "--setenv", "HOME", "/tmp/home",
            "--setenv", "LANG", "C.UTF-8", "--setenv", "MALLOC_ARENA_MAX", "2",
            "--setenv", "CARGO_TARGET_DIR", "/tmp/target", "--chdir", "/tmp/repo",
            "sh", "-ec", """
                code=0
                node scripts/feature-tests.mjs --local benchmark >/tmp/summary || code=$?
                cat /tmp/summary >&2
                test "$code" = 0 || test "$code" = 42 || exit 78
                cat /tmp/feature-*.json
                exit "$code"
            """,
        ], stdout=subprocess.PIPE, timeout=315)
        if result.returncode not in (0, 42):
            destination.write_text(json.dumps(dict(head=head, seconds=time.monotonic()-start,
                                                   status="SETUP", exit=result.returncode)))
            return 78
        report = json.loads(result.stdout)
        assert report["context"] == {"local": True, "head": head}
        group, = report["groups"]
        assert group["name"] == "benchmark"
        assert group["status"] == ("FAIL" if result.returncode else "PASS")
        with destination.open("x") as file:
            json.dump(dict(head=head, seconds=time.monotonic()-start, result=group), file)
        return result.returncode


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 4:
        sys.exit("Usage: python3 -IB scripts/qualify_benchmark.py IMAGE NEW_RESULTS_DIRECTORY LOCKFILE")
    os.umask(0o077)
    image = Path(sys.argv[1]).resolve(strict=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve(strict=True)
    results = Path(sys.argv[2])
    assert not subprocess.check_output(["git", "status", "--porcelain"])
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    results.mkdir()
    # Fixed sample size, no replacements. One failure fails the qualification.
    codes = []
    for i in range(1, 11):
        with open(sys.argv[3], "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            print("Trial", i, flush=True)
            codes.append(trial(image, target, head, results / f"{i:02d}.json"))
        # Linux flock may otherwise let this process barge ahead of queued jobs.
        if i < 10:
            time.sleep(1)
    sys.exit(max(codes))
