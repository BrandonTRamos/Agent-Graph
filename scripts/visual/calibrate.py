"""Trusted maintainer exercise. Each trial gets a fresh namespace and clean commit."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

# Change the real view immediately before capture in a disposable checkout.
FAULTS = {
    "rail": ("edit", 'document.querySelector(".cv-route.return").style.transform="translateX(8px)"'),
    "approval": ("gate", 'document.querySelector(".approval .primary").style.cssText="max-width:32px;overflow:hidden"'),
    "theme": ("reviews", 'document.documentElement.classList.remove("light")'),
    "reviewers": ("reviews", 'document.querySelector(".review-card .review-action").remove()'),
    "focus": ("gate", 'document.activeElement.style.outline="none"'),
    "connections": ("edit", 'document.querySelector(".cv-route").remove()'),
    "overlap": ("edit", 'document.querySelector("[data-card=tests]").style.transform="translateY(-90px)"'),
    "reason": ("gate", 'const e=document.querySelector(".approval .row label");e.style.whiteSpace="normal";e.querySelector("input").style.flex="0 1 100%"'),
    "labels": ("edit", 'document.querySelector(".cv-copy b").style.width="5px"'),
    "controls": ("edit", 'document.querySelector(".cv-body").setAttribute("aria-hidden","true")'),
    "obscured": ("gate", 'const b=document.querySelector(".approval .primary").getBoundingClientRect();const o=document.createElement("div");o.style.cssText="position:fixed;z-index:9999;width:40px;height:40px;left:"+b.left+"px;top:"+b.top+"px";document.body.append(o)'),
    "scale": ("gate", 'Object.defineProperty(window,"devicePixelRatio",{value:2})'),
}


def inject(repo, fault):
    path = repo / "scripts/visual/capture.py"
    source = path.read_text()
    marker = "        app.check_errors()"
    assert source.count(marker) == 1
    name, script = FAULTS[fault]
    path.write_text(source.replace(marker, f"        if name == {name!r}:\n            app.evaluate({script!r})\n" + marker))


def trial(image, target, fault):
    with tempfile.TemporaryDirectory() as temp:
        repo = Path(temp) / "repo"
        subprocess.run(["git","clone","-q","--no-local","--template=",".",repo],check=True)
        subprocess.run(["git","remote","remove","origin"],check=True,cwd=repo)
        if fault == "missing":
            (repo / "scripts/visual/webkit-v1/edit.png").unlink()
        elif fault == "blank":
            # WebKit can keep a top-layer dialog visible over a hidden body.
            # Substitute an opaque flat PNG at the screenshot boundary.
            path = repo / "scripts/visual/capture.py"
            capture = 'app.call(app.session + "/screenshot")'
            source = path.read_text()
            assert source.count(capture) == 1
            path.write_text(source.replace(capture, """app.evaluate('''
              const canvas = document.createElement("canvas");
              canvas.width = innerWidth;
              canvas.height = innerHeight;
              canvas.getContext("2d").fillRect(0, 0, innerWidth, innerHeight);
              return canvas.toDataURL("image/png").split(",")[1];
            ''')"""))
        elif fault in FAULTS:
            inject(repo, fault)
        if fault and fault != "font":
            subprocess.run(["git","-c","user.name=Test","-c","user.email=test@example.invalid",
                            "commit","-qam","Visual sensitivity"], check=True, cwd=repo)
        start = time.monotonic()
        result = subprocess.run([
            "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", image, "/", "--dev", "/dev", "--proc", "/proc",
            *(["--tmpfs", "/usr/share/fonts/truetype/liberation"] if fault == "font" else []),
            "--tmpfs", "/tmp", "--dir", "/tmp/home", "--dir", "/tmp/.X11-unix",
            "--ro-bind", repo, "/tmp/repo", "--ro-bind", target, "/tmp/target",
            "--ro-bind", shutil.which("node"), "/tmp/bin/node",
            "--clearenv", "--setenv", "PATH", "/tmp/bin:/usr/bin:/bin",
            "--setenv", "HOME", "/tmp/home", "--setenv", "LANG", "C.UTF-8",
            "--setenv", "CARGO_TARGET_DIR", "/tmp/target", "--chdir", "/tmp/repo",
            "sh", "-c", """
                node scripts/feature-tests.mjs --local visual > /tmp/log
                code=$?
                cat /tmp/log
                test "$code" = 78 || cat /tmp/feature-*.json
                exit "$code"
            """,
        ], capture_output=True, text=True, timeout=200)
        code = result.returncode
        print(fault or "clean", code, round(time.monotonic()-start,3), flush=True)
        if fault in ("missing","scale","font","blank"):
            assert code == 78 and "Verified " not in result.stdout
            assert "visual setup=" + fault in result.stdout
            return
        assert code == (42 if fault else 0)
        group = json.loads(result.stdout.splitlines()[-1])["groups"][0]
        frames = group["visual"]
        print(group["durationMs"], [(f["name"], f["changed"], f["errors"]) for f in frames],flush=True)
        if fault:
            name, _ = FAULTS[fault]
            check = {"reason":"labels","obscured":"approval","connections":"edges"}.get(fault, fault)
            frame = next(f for f in frames if f["name"]==name)
            assert check in frame["errors"]
            if fault in ("rail","approval","theme","reviewers"):
                assert frame["changed"]>0
            # The namespace and its scratch are already gone.
            restore(result.stdout.split("Evidence ")[0], Path(temp)/"crops")


def restore(log, out):
    subprocess.run(["node",Path(__file__).with_name("artifacts.mjs"),out],input=log,text=True,check=True)
    files = [(out/(kind+".ppm")).read_bytes() for kind in ("expected","actual","difference")]
    assert all(len(f)==96*64*3+13 for f in files)
    return files


if __name__ == "__main__":
    if not __debug__ or len(sys.argv)!=3 or sys.argv[2] not in ("clean","faults",*FAULTS,"missing","font","blank"):
        sys.exit("Usage: python3 -IB scripts/visual/calibrate.py IMAGE clean|faults|FAULT")
    target = Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve(strict=True)
    mode = sys.argv[2]
    jobs = ([None]*10 if mode=="clean" else [*FAULTS,"missing","font","blank"] if mode=="faults" else [mode])
    for job in jobs:
        trial(Path(sys.argv[1]).resolve(strict=True),target,job)
