# Offline Linux test Command

Use this environment only for the Agent Graph repository on a disposable Linux test Host. Run the acceptance exercise below before enabling the Workflow. No production accounts or display are required. The existing Developer Command remains the path for quality, bundling and supported fast checks. The Host must explicitly opt this Project into a second, fixed test entry point. A Workflow cannot specify a Host executable, mount, SDK, display, network or image.

## Prepare public inputs

Use a trusted committed revision on x86-64 Ubuntu 24.04 or compatible Linux, a systemd user session with delegated CPU, memory and PID controllers, Python 3.12, bubblewrap 0.11, unprivileged nested user namespaces and the [Linux build prerequisites](linux.md). Provide a native packaged Firefox (no Snap launcher), Xvfb, WebKitGTK 4.1, the Python system packages for websockets, GI and D-Bus, fontconfig, Ubuntu language-selector-common, fonts-liberation, fonts-noto-core and fonts-dejavu-core. Use an unprivileged account. A Host that denies nested user namespaces or lacks resource enforcement must stop.

1. Build and verify the [project quality SDK](quality.md#offline-developer-sdk) from the reviewed lockfiles. Keep the original SDK and its receipts private. Use Rust 1.100.1 GNU (including its checksum-pinned rustdoc for discovery and doctests) and Node 22.24.0. Never copy a personal Cargo or npm cache.
2. Separately obtain the public [Rust llvm-tools-preview archive](https://static.rust-lang.org/dist/2026-11-27/llvm-tools-1.100.1-x86_64-unknown-linux-gnu.tar.xz) and Ubuntu noble `webkit2gtk-driver_2.52.6-0ubuntu0.24.04.2_amd64.deb`. The [stager](../scripts/offline/stage.py) pins their SHA-256 from the matching Rust channel manifest and Ubuntu package index. No downloads occur during staging or execution.
3. In a private directory outside all checkouts, choose a fresh absolute image path. Stage from the installed, trusted distribution. Review the selected distribution inputs and resulting digest on the first build. Use the same digest on every Run. Deliberate changes to any component require a newly reviewed pin.

```sh
umask 077
image="$private/linux-v1"
pin=$(python3 -IB scripts/offline/stage.py "$image" "$sdk" "$llvm_archive" "$driver_deb") || exit 1
printf '%s\n' "$pin"
cargo build --locked --offline -p agent-graph-service
python3 -I scripts/offline/acceptance.py "${CARGO_TARGET_DIR:-target}/debug/agent-graph-service" "$sdk" "$image" "$pin"
```

Only package-owned public distribution files selected by the stager and checked against the installed package database are copied. The dpkg checksums detect local drift. The trust root is the reviewed distribution and SDK, plus the independent SHA-256 pin of the full image and SDK trees. Staging synthesizes user records, fonts configuration and machine identity. It never exports Host /etc, home, /run, /tmp, a package database, devices or a system bus. Do not add extra mounts or secrets under either tree. Keep both trees private, static and owned by the service user. The Host owner and kernel are trusted.

## Public acceptance

[The exercise](../scripts/offline/acceptance.py) copies the service and stages its own test peer, Project, synthetic secret, sibling SDK, selected SDK and private state. It uses the service socket to save, approve and watch actual Developer Commands. It works on committed HEAD only. The optional `PROBE_ONLY=developer`, `PROBE_ONLY=verdicts` and `PROBE_ONLY=lifecycle` selections are focused diagnostics and cannot certify the entire environment.

- The ordinary [Developer probe](../scripts/offline/developer.sh) compiles and starts the actual service, checks kernel denials, creates a Git fixture and runs the desktop Node group via the local evidence contract.
- The separate `["agent-graph-offline-tests","probe"]` Command takes only AG_HEAD. It tests loopback HTTP and IPC, verifies read-only inputs, installs locked packages, builds release and automation clients twice, runs the exact nested Developer socket-denial regression, checks process counters and starts a Wait Run through an installed WebKitGTK client on private Xvfb and D-Bus. It requires a positive one-test result. This diagnostic cannot supply suite evidence.
- The verdict exercise checks a failing assertion (42 and a replay command), a skip (78) and a corrected revision (0) without forwarding the planted failure text.
- The lifecycle exercise commits isolated fixtures in its temporary clone. A no-op with exit zero must stop. A bounded Python inventory must produce a verified report. Two simultaneous Runs bind the same port in different namespaces and hold distinct locks on their own inputs. Cancellation and service death followed by restart must release both locks, retire the original sandbox records and preserve a draft. Removing the disposable SDK's Clippy driver must stop with setup exit 78. The fixtures have no reviewers, provider sessions or publication operations.

## Command contract for integration

Use a Developer Command with `argv: ["agent-graph-offline-tests"]`, `cwd: "."`, no disposableOutputs and the four [frozen evidence parameters](feature-tests.md#command-interface-for-suite-authors) AG_HEAD, AG_TEST_CONTEXT, AG_TEST_GROUPS and AG_TEST_INVENTORY. Keep the inventory digest and names in the Snapshot. Set a timeout that covers the build and suite ceilings. Reserve 1200 seconds for the probe. The shipped Workflow remains unchanged by this slice.

In the **test service environment only**, select `AGENT_GRAPH_DEVELOPER_TOOLS=gcc,sdk`, `AGENT_GRAPH_SDK_LARGE_BUILDS=1`, and use [per-project SDK mapping](commands.md#select-an-sdk-per-project). Set `AGENT_GRAPH_OFFLINE_TESTS` to a JSON map from the same canonical registered checkout to a pair containing the absolute image directory and its lowercase SHA-256 pin. For example, `{"/srv/test/Agent-Graph":["/srv/test-images/linux-v1","<64 hex digits>"]}`. The default SDK cannot opt in. The public acceptance harness configures this itself without changing any Host settings.

The fixed launcher checks the pin before running candidate code. It creates a fresh PID, network, mount, user, IPC and UTS namespace with no capabilities, no new privileges, synthetic devices, private proc, only loopback and a syscall filter. It allows nested Linux user namespaces, local IPC and loopback traffic only in this separate environment. The normal Developer filter still denies them. This is shared-kernel isolation. It requires a patched, trusted Linux Host. No KVM device or container daemon is involved.

A transient user scope caps each invocation at eight CPUs, 32 GiB resident memory, zero swap and 2048 tasks. The launcher checks the effective limits. Scratch is a 24 GiB tmpfs with a 1 GiB individual file limit. New Commands pay for a new build. Warm measurements reuse only the current candidate's temporary target. The image, registered project's SDK and private Workspace are read-only. A clean Git clone of the reported commit has no remote. All mutable caches, databases, build products, sockets and reports live inside the namespace. The service's existing cancellation, pidfd and restart barriers cover the namespace. There is no writable Host output directory to sweep.

[run.sh](../scripts/offline/run.sh) prepares the toolchain, release binaries and AGENT_GRAPH_QUALITY_SDK. Register downstream suites in the [existing adapters](../scripts/feature-tests/suites.mjs). The nested simulated delivery fixture substitutes only the test invocation with bounded delivery and desktop regressions when it sees the reserved Command. The complete Workflow exercise belongs outside its own suite.

The suite runner's `--isolated` mode saves the discovery plan separately. Before teardown the embedded launcher checks the inventory, clean checkout, digest, context, plan and report and emits bounded summaries. Require exit 0 plus verified evidence for advancement. Exit 42 carries REPAIR lines for confirmed failures. Setup failures, missing prerequisites, signals, timeouts, absent reports and other exits stop. The candidate still controls its own tests and can falsify evidence. Review those sources. Neither the pin nor the report is an attestation of test quality.

For the visual retention exercise, run the acceptance command above with `PROBE_ONLY=visual` and `CARGO_TARGET_DIR` pointing at the private release builds. The fixture commits those four binaries to its disposable local clone, shifts the return rail and requires exit 42. It reconnects after teardown and reconstructs the expected, actual and difference crops from the saved Attempt. See [Visual comparisons](visual-tests.md).

## Local acceptance evidence

Measured on a shared x86-64 Linux Host with disposable state. Timings include other jobs competing for resources and are observations, not performance thresholds.

| Revision | Boundary | Observation |
| --- | --- | --- |
| `c1f54ec` | Service, reserved probe | 595.867 s total, including cold release 470 s and warm release 46 s. Private IPC, simulated HTTP, exact nested denial, installed Wait operation and client teardown passed. The later lifecycle assertion counted unrelated new inspection records. The current check pins the interrupted workers' records and verifies their locks. |
| `bc22d90` | Ordinary Developer | 70.585 s including 94/94 desktop assertions in 4.805 s. Local Git and proc CPU/RSS worked. Service startup, named IPC, simulated HTTP and nested user namespaces returned EPERM. No Firefox, WebKitWebDriver, WebKitGTK runtime, Xvfb, fonts or session bus. |
| `bc22d90` | Reserved Command via public service | No-op rejected (78), Python 12/12 in 12.398 s with a verified digest, simultaneous port reuse and both teardown paths passed, draft retained. Removing the SDK tool stopped before payload in 9.321 s (78). |
| `bc22d90` | Image prerequisites | An initial Firefox run found a 74 px label in a 70 px slot. The unchanged canvas suite passed with the distribution fonts and metric aliases. A compiled Rust profile merged with llvm-profdata and reported by llvm-cov covered the sample line. |
| `63293ca` | Public service on the final image | Probe passed in 320.141 s. Release builds took 242 s cold and 38 s warm. Private IPC, simulated HTTP, LLVM tools, font matches, nested service denial and installed Wait interaction passed. |
| `63293ca` | Combined harness | Developer 38.272 s with 94/94 desktop checks in 3.739 s. No-op rejected (78) in 7.437 s. Python 12/12 in 8.249 s, 15.050 s for the Command. Concurrent endpoints, cancellation, restart and retained draft passed. Missing tool rejected (78) in 6.304 s. |
| `63293ca` | Evidence checks | 22/22 contract tests passed inside the staged filesystem after including rustdoc. Bounded service fixture on this base returned 42, 78 and 0 respectively in 14.434, 13.861 and 14.245 s. The failing assertion emitted only a replay command. |

These probes do not certify the entire suite inventory, establish benchmark compliance or substitute for the final simulated delivery exercise.
