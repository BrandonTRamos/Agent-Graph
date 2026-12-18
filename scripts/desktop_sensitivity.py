"""Maintainer exercise on trusted source. Run after the two release builds."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import time


def exercise(image, root):
    repo, target = root / "repo", root / "target"
    subprocess.run(["git", "clone", "-q", "--no-hardlinks", "--template=", ".", repo], check=True)
    subprocess.run(["git", "remote", "remove", "origin"], cwd=repo, check=True)
    shutil.copytree("desktop/node_modules", repo / "desktop/node_modules", symlinks=True)
    # Never replace even the caller's test binary. Prime only the private copy.
    build = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release"
    target.mkdir()
    subprocess.run(["cp", "-a", "--reflink=auto", build, target], check=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE="true",
               npm_config_offline="true")

    def check(name, failed_after=None):
        start = time.monotonic()
        for command in (["npm", "--prefix", "desktop", "run", "bundle"],
                        # Only relink the test shell without optimization. The Vite
                        # production bundle and all Rust dependencies stay optimized.
                        ["cargo", "rustc", "-j1", "--offline", "--locked", "--release",
                         "-p", "agent-graph", "--features", "test-automation",
                         "--bin", "agent-graph-test", "--", "-C", "opt-level=0"]):
            subprocess.run(command, cwd=repo, env=env, check=True, capture_output=True, timeout=900)
        result = subprocess.run([
            "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", image, "/", "--dev", "/dev", "--proc", "/proc",
            "--tmpfs", "/tmp", "--dir", "/tmp/home", "--dir", "/tmp/.X11-unix",
            "--ro-bind", repo, "/tmp/repo", "--ro-bind", target, "/tmp/target",
            "--ro-bind", shutil.which("node"), "/tmp/bin/node",
            "--clearenv", "--setenv", "PATH", "/tmp/bin:/usr/bin:/bin",
            "--setenv", "HOME", "/tmp/home", "--setenv", "LANG", "C.UTF-8",
            "--setenv", "CARGO_TARGET_DIR", "/tmp/target", "--chdir", "/tmp/repo",
            "sh", "scripts/smoke.sh", "--editor",
        ], capture_output=True, text=True, timeout=120)
        steps = ["production", "ready", "keyboard", "save", "reopen"]
        if failed_after:
            steps = steps[:steps.index(failed_after) + 1]
        expected = ["Journey " + step for step in steps]
        expected.append("Journey assertion failed" if failed_after else "Editor exercise passed")
        assert result.returncode == int(bool(failed_after)), name
        # WebKit can write distribution diagnostics to stdout too.
        markers = [line for line in result.stdout.splitlines()
                   if line.startswith(("Journey ", "Editor exercise "))]
        assert markers == expected, name
        if failed_after:
            message = "Saved" if name == "save" else "Create Workflow"
            assert "Missing " + message in result.stdout.splitlines(), name
        print(name, "exit", result.returncode, round(time.monotonic() - start, 2), "s", flush=True)

    for name, path, before, after, checkpoint in [
        ("save", "editor/WorkflowEditor.tsx", 'onClick={() => request("save")}',
         'onClick={() => request("validate")}', "keyboard"),
        ("keyboard", "WorkflowsView.tsx", 'onClick={() => editor.current?.createNew(selected?.path)}',
         'onClick={(e) => e.detail && editor.current?.createNew(selected?.path)}', "ready"),
    ]:
        file = repo / "desktop/src" / path
        original = file.read_text()
        assert original.count(before) == 1
        file.write_text(original.replace(before, after))
        check(name, checkpoint)
        file.write_text(original)
        check(name + " corrected")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2:
        sys.exit("Usage: python3 -IB scripts/desktop_sensitivity.py PRIVATE_LINUX_IMAGE")
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(directory))
