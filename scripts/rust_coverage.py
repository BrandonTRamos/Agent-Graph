"""Linux production-line coverage, including services stopped by SIGKILL."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
HOSTED = {"runs", "projects", "composition", "triggers", "legacy", "approvals", "mcp", "replies", "recovery"}
TEST_ONLY = {"service/src/fuzz.rs", "service/src/workflow/decisions.rs"}


def output(*args):
    return subprocess.check_output(args, text=True)


def compile_targets(action, *args):
    events = output("cargo", action, "--locked", "--workspace", "--all-features",
                    "--message-format=json-render-diagnostics", *args)
    return [r for r in map(json.loads, events.splitlines())
            if r.get("executable") and r["profile"]["test"] == (action == "test")]


def mappings(objects, profile):
    data = output("llvm-cov", "export", "-format=lcov", f"-instr-profile={profile}",
                  *(arg for obj in objects for arg in ("-object", obj["executable"])))
    files = {}
    for line in data.splitlines():
        if line.startswith("SF:"):
            lines = files.setdefault(os.path.relpath(line[3:]), {})
        elif line.startswith("DA:"):
            n, hits = map(int, line[3:].split(",")[:2])
            lines[n] = lines.get(n, False) or hits > 0
    return files


# Pin complete coverage of these decision implementations. rustfmt puts
# top-level closing braces in column zero. Include every matching impl block.
DECISIONS = {
    "service/src/authority.rs": "impl Grant {",
    "service/src/approval.rs": "impl Authorization {",
    "service/src/workflow/check.rs": "impl<'a> Availability<'a> {",
}


def critical_lines(file, lines):
    if file == "service/src/run/recovery.rs":
        return set(lines)
    selected = set()
    inside = False
    for number, text in enumerate(Path(file).read_text().splitlines(), 1):
        if text == DECISIONS[file]:
            inside = True
        if inside and number in lines:
            selected.add(number)
        if text == "}":
            inside = False
    if not selected:
        raise SystemExit(f"Missing critical implementation in {file}")
    return selected


def measure(tmp, hosted):
    # Use an exec wrapper that preserves Cargo's hyphenated CARGO_BIN_EXE_* keys.
    wrapper = tmp / "instrument"
    wrapper.write_text('''#!/usr/bin/env python3
import os, sys
os.execvp(sys.argv[1], sys.argv[1:] + ["-C", "instrument-coverage",
                                     "-C", "llvm-args=-runtime-counter-relocation"])
''')
    wrapper.chmod(0o700)
    os.environ["RUSTC_WORKSPACE_WRAPPER"] = str(wrapper)
    os.environ["LLVM_PROFILE_FILE"] = str(tmp / "build-%m.profraw")
    bins = compile_targets("build", "--bins")
    tests = compile_targets("test", "--tests", "--no-run")
    if hosted:
        tests = [t for t in tests if t["target"]["kind"] != ["test"]
                 or t["target"]["name"] in HOSTED]
        found = {t["target"]["name"] for t in tests if t["target"]["kind"] == ["test"]}
        if found != HOSTED:
            raise SystemExit(f"Missing hosted suites: {HOSTED - found}")
    profiles = tmp / "profiles"
    profiles.mkdir()
    # Separate counters per process. %c writes through mmap before abrupt shutdown.
    os.environ["LLVM_PROFILE_FILE"] = str(profiles / "%p-%m.profraw")
    for test in tests:
        name = test["target"]["name"]
        print(f"Testing {name}", flush=True)
        env = os.environ.copy()
        if test["target"]["kind"] == ["test"]:
            env["LLVM_PROFILE_FILE"] = str(profiles / "%p-%m%c.profraw")
        threads = 2 if hosted else 6
        subprocess.run([test["executable"], f"--test-threads={threads}", "--quiet"],
                       cwd=Path(test["manifest_path"]).parent, env=env, check=True)

    # Exercise both launchers without opening a WebView or using a real account.
    apps = {b["target"]["name"]: b["executable"] for b in bins}
    for key in ("TAURI_WEBVIEW_AUTOMATION", "WEBKIT_INSPECTOR_SERVER",
                "WEBKIT_INSPECTOR_HTTP_SERVER"):
        env = {"LLVM_PROFILE_FILE": os.environ["LLVM_PROFILE_FILE"], key: "1"}
        result = subprocess.run([apps["agent-graph"]], env=env, capture_output=True, timeout=10)
        if result.returncode != 78 or b"Remote desktop control disabled" not in result.stderr:
            raise SystemExit(f"Desktop accepted {key}")
    if output(apps["agent-graph-test"], "--benchmark-build").strip():
        raise SystemExit("Debug desktop claimed benchmark eligibility")

    profile = tmp / "combined.profdata"
    subprocess.run(["llvm-profdata", "merge", "-sparse", profiles, "-o", profile], check=True)
    production = mappings(bins, profile)
    units = mappings([t for t in tests if t["target"]["kind"] != ["test"]], profile)
    integration = mappings([t for t in tests if t["target"]["kind"] == ["test"]], profile)
    files = {str(f) for src in ("service/src", "local-api/src", "desktop/src-tauri/src")
             for f in Path(src).rglob("*.rs")} - TEST_ONLY
    counts = {}
    critical = set(DECISIONS) | {"service/src/run/recovery.rs"}
    if critical - files:
        raise SystemExit(f"Missing critical source: {critical - files}")
    missing = {}
    unit_total = 0
    for file in sorted(files):
        lines = production.get(file)
        if not lines:
            raise SystemExit(f"Missing production mapping for {file}")
        hits = {n for n in lines if units.get(file, {}).get(n, False)}
        unit_total += len(hits)
        covered = sum(hit or n in hits or integration.get(file, {}).get(n, False)
                      for n, hit in lines.items())
        if file in critical:
            required = critical_lines(file, lines)
            print(f"Critical unit lines {len(hits & required)}/{len(required)} {file}")
            if required - hits:
                missing[file] = sorted(required - hits)
        counts[file] = (covered, len(lines))
        print(f"{covered:4}/{len(lines):4} {100*covered/len(lines):5.1f}% {file}")
    return counts, missing, unit_total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hosted", action="store_true", help="GitHub-hosted compatible suites")
    args = parser.parse_args()
    os.chdir(ROOT)
    host = output("rustc", "-vV").split("host: ")[1].splitlines()[0]
    tools = Path(output("rustc", "--print", "sysroot").strip()) / "lib/rustlib" / host / "bin"
    os.environ["PATH"] = str(tools) + os.pathsep + os.environ["PATH"]
    with tempfile.TemporaryDirectory() as temp:
        counts, missing, unit_total = measure(Path(temp), args.hosted)
    covered, total = map(sum, zip(*counts.values()))
    print(f"Rust unit coverage: {unit_total}/{total} ({100*unit_total/total:.2f}%)")
    print(f"Rust production coverage: {covered}/{total} ({100*covered/total:.2f}%)")
    if missing:
        raise SystemExit(f"Uncovered critical lines: {missing}")
    if unit_total * 100 < total * 19:
        raise SystemExit("Unit coverage fell below 19%")
    if args.hosted and covered * 100 < total * 54:
        raise SystemExit("Hosted Linux coverage fell below 54%")
    if not args.hosted and (covered * 100 < total * 90 or any(not a for a, _ in counts.values())):
        raise SystemExit("Expected 90% overall and coverage in every Rust module")


if __name__ == "__main__":
    main()
