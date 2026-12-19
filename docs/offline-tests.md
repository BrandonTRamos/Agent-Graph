# Offline Linux test Command

Use this environment only for the Agent Graph repository on a disposable Linux test Host. Run the acceptance exercise below before using [Full verification](workflows.md#full-verification). No production accounts or display are required. The existing Developer Command remains the path for quality, bundling and supported fast checks. The Host must explicitly opt this Project into a second, fixed test entry point. A Workflow cannot specify a Host executable, mount, SDK, display, network or image.

## Prepare public inputs

Use a trusted committed revision on x86-64 Ubuntu 24.04 or compatible Linux, a systemd user session with delegated CPU, memory and PID controllers, Python 3.12, bubblewrap 0.11, unprivileged nested user namespaces and the [Linux build prerequisites](linux.md). Provide a native packaged Firefox (no Snap launcher), Xvfb, WebKitGTK 4.1, the Python system packages for websockets, GI and D-Bus, fontconfig, Ubuntu language-selector-common, fonts-liberation, fonts-noto-core and fonts-dejavu-core. Use an unprivileged account. A Host that denies nested user namespaces or lacks resource enforcement must stop.

1. Build and verify the [project quality SDK](quality.md#offline-developer-sdk) from the reviewed lockfiles. Keep the original SDK and its receipts private. Use Rust 1.100.1 GNU (including its checksum-pinned rustdoc for discovery and doctests) and Node 22.24.0. Never copy a personal Cargo or npm cache.
2. Separately obtain the public [Rust llvm-tools-preview archive](https://static.rust-lang.org/dist/2026-11-27/llvm-tools-1.100.1-x86_64-unknown-linux-gnu.tar.xz) and Ubuntu noble `webkit2gtk-driver_2.52.6-0ubuntu0.24.04.2_amd64.deb`. The [stager](../scripts/offline/stage.py) pins their SHA-256 from the matching Rust channel manifest and Ubuntu package index. No downloads occur during staging or execution.
3. Prepare the [pinned Mesa sources and build tools](#software-renderer) in a separate private directory.
4. In a private directory outside all checkouts, choose a fresh absolute image path. Stage from the installed, trusted distribution. Review the selected distribution inputs and resulting digest on the first build. Use the same digest on every Run. Deliberate changes to any component require a newly reviewed pin.

```sh
umask 077
image="$private/linux-v1"
pin=$(python3 -IB scripts/offline/stage.py "$image" "$sdk" "$llvm_archive" "$driver_deb" "$mesa_inputs") || exit 1
printf '%s\n' "$pin"
cargo build --locked --offline -p agent-graph-service
python3 -I scripts/offline/acceptance.py "${CARGO_TARGET_DIR:-target}/debug/agent-graph-service" "$sdk" "$image" "$pin"
```

For installed distribution files, the stager selects only package-owned inputs and checks them against the installed package database. The separately pinned rustdoc, coverage tools, WebDriver and Mesa runtime also enter the combined receipt. The dpkg checksums detect local drift. The trust root is the reviewed distribution and SDK, plus the independent SHA-256 pin of the full image and SDK trees. Staging synthesizes user records, fonts configuration and machine identity. It never exports Host /etc, home, /run, /tmp, a package database, devices or a system bus. Do not add extra mounts or secrets under either tree. Keep both trees private, static and owned by the service user. The Host owner and kernel are trusted.

## Software renderer

The entire disposable X11 image uses an upstream Mesa 26.1.6 softpipe build. EGL and GLX previously loaded a distribution Gallium library linked to LLVM even with software rendering selected. This image uses GLVND, EGL, DRI GLX and GBM with only softpipe, LLVM disabled and no Vulkan drivers. It leaves the distribution's other DRI paths, LLVM libraries, Rust coverage tools and project SDK intact. It makes no production graphics changes. It does not qualify GPU or Wayland behavior.

Prepare inputs **before** staging, on a connected machine with the trusted checkout. The [input lock](../scripts/offline/mesa-inputs.lock) gives each SHA-256, local name and original public URL. Sources are the [Mesa release checksum](https://docs.mesa3d.org/relnotes/26.1.6.html), [Meson 1.8.5 wheel](https://pypi.org/project/meson/1.8.5/) and 72 Ubuntu Noble and Pop package index entries. Preserve verified copies if a package rotates off the mirror. Never substitute the latest version.

```sh
set -eu
umask 077
mkdir "$mesa_inputs"
while read -r digest name url; do
    curl --fail --location --proto '=https' --output "$mesa_inputs/$name" "$url"
    printf '%s  %s\n' "$digest" "$name" | (cd "$mesa_inputs" && sha256sum --check -)
done < scripts/offline/mesa-inputs.lock
```

Stage once as an unprivileged maintainer from trusted code, outside the candidate checkout. Use a matching Noble amd64 builder with GCC and G++ 13.3.0-6ubuntu2~24.04.2, GNU ld 2.42, Python 3.12.3, pkgconf 1.8.1, dpkg-deb and the matching system headers and development libraries. The [build recipe](../scripts/offline/build-mesa.sh) runs with 12 Ninja jobs in private scratch under bubblewrap. It sees the builder's read-only /usr and tool alternatives, a fresh /proc, synthetic devices, verified inputs and an empty output directory. The builder drops all capabilities, disables nested user namespaces and isolates the network. No package is installed on the Host. Milestones and build diagnostics go to stderr. Only a successful combined receipt goes to stdout.

The builder distribution remains a trust input. A compiler or library change can change the output. Staging accepts only the five regular files in the [runtime lock](../scripts/offline/mesa-runtime.sha256) with the reviewed hashes. Replacement uses new inodes because distribution DRI drivers share hard links. Use an absent target directory. Discard a partial result on failure. A mismatch requires review of the builder, public inputs, output bytes, dependency closure and new combined receipt. Never take a runtime overlay from a candidate. Repeat visual comparisons, installed and preview journeys, offline acceptance and performance qualification on any replacement.

To test staging against an existing reviewed image and the same SDK, use the following in place of stage.py. It rejects a corrupt source and a pre-existing destination, stages a fresh image, checks sibling driver preservation and verifies the old and new receipts. Keep the previous image, SDK and input archives read-only.

```sh
pin=$(python3 -IB scripts/offline/qualify-mesa.py "$sdk" "$llvm_archive" "$driver_deb" \
    "$mesa_inputs" "$previous_image" "$previous_pin" "$image") || exit 1
```

## Public acceptance

[The exercise](../scripts/offline/acceptance.py) copies the service and stages its own test peer, Project, synthetic secret, sibling SDK, selected SDK and private state. It uses the service socket to save, approve and watch actual Developer Commands. It works on committed HEAD only. The optional `PROBE_ONLY=settings`, `PROBE_ONLY=developer`, `PROBE_ONLY=verdicts` and `PROBE_ONLY=lifecycle` selections are focused diagnostics and cannot certify the entire environment.

- The settings exercise rejects uppercase pins, parent traversal, relative map entries and disabled large builds before launching any payload.
- The ordinary [Developer probe](../scripts/offline/developer.sh) compiles and starts the actual service, checks kernel denials, creates a Git fixture and runs the desktop Node group via the local evidence contract.
- The separate `["agent-graph-offline-tests","probe"]` Command takes only AG_HEAD. It tests loopback HTTP and IPC, verifies read-only inputs, installs locked packages, builds release and automation clients twice, runs the exact nested Developer socket-denial regression, checks process counters and starts a Wait Run through an installed WebKitGTK client on private Xvfb and D-Bus. It requires a positive one-test result. This diagnostic cannot supply suite evidence.
- The verdict exercise checks a failing assertion (42 and a replay command), a skip (78) and a corrected revision (0) without forwarding the planted failure text.
- The lifecycle exercise commits isolated fixtures in its temporary clone. A no-op with exit zero must stop. A bounded Python inventory must produce a verified report. Two simultaneous Runs bind the same port in different namespaces and hold distinct locks on their own inputs. Cancellation and service death followed by restart must release both locks, retire the original sandbox records and preserve a draft. Removing the disposable SDK's Clippy driver must stop with setup exit 78. The fixtures have no reviewers, provider sessions or publication operations.

## Command contract for integration

Use a Developer Command with `argv: ["agent-graph-offline-tests"]`, `cwd: "."`, `resolveEnvironment: true`, no disposableOutputs and the four [frozen evidence parameters](feature-tests.md#command-interface-for-suite-authors) AG_HEAD, AG_TEST_CONTEXT, AG_TEST_GROUPS and AG_TEST_INVENTORY. Keep the inventory digest and names in the Snapshot. The Full verification Run tests Step allows 14,400 seconds, including setup and teardown. Reserve 1,200 seconds for the separate probe.

In the **test service environment only**, select `AGENT_GRAPH_DEVELOPER_TOOLS=gcc,sdk`, `AGENT_GRAPH_SDK_LARGE_BUILDS=1`, and use [per-project SDK mapping](commands.md#select-an-sdk-per-project). Set `AGENT_GRAPH_OFFLINE_TESTS` to a JSON map from the same canonical registered checkout to a pair containing the absolute image directory and its lowercase SHA-256 pin. For example, `{"/srv/test/Agent-Graph":["/srv/test-images/linux-v1","<64 hex digits>"]}`. All map keys and image paths must be absolute and free of parent traversal. The service checks every entry. The default SDK cannot opt in. The public acceptance harness configures this itself without changing any Host settings.

The fixed launcher checks the pin before running candidate code. It creates a fresh PID, network, mount, user, IPC and UTS namespace with no capabilities, no new privileges, synthetic devices, private proc, only loopback and a syscall filter. It allows nested Linux user namespaces, local IPC and loopback traffic only in this separate environment. The normal Developer filter still denies them. This is shared-kernel isolation. It requires a patched, trusted Linux Host. No KVM device or container daemon is involved.

A transient user scope caps each invocation at eight CPUs, 32 GiB resident memory, zero swap and 2048 tasks. The launcher checks the effective limits. Scratch is a 24 GiB tmpfs with a 1 GiB individual file limit. New Commands pay for a new build. Warm measurements reuse only the current candidate's temporary target. The image, registered project's SDK and private Workspace are read-only. Launcher Git checks disable replacement objects, hooks, filesystem monitors and transports. Only cloning the read-only local input permits the file transport. The clean clone of the reported commit has no remote. All mutable caches, databases, build products, sockets and reports live inside the namespace. The service's existing cancellation, pidfd and restart barriers cover the namespace. There is no writable Host output directory to sweep.

[run.sh](../scripts/offline/run.sh) prepares the toolchain, release binaries and AGENT_GRAPH_QUALITY_SDK. Register downstream suites in the [existing adapters](../scripts/feature-tests/suites.mjs). The SDK group exercises the shipped quick delivery path. Only [the manual Workflow exercise](feature-tests.md#manual-workflow-exercise) requests all groups. The isolated runner receives no exercise selector.

The suite runner's `--isolated` mode saves the discovery plan separately. Before teardown the embedded launcher checks the inventory, clean checkout, digest, context, plan and report and emits bounded summaries. Only exit 0 with complete verified evidence succeeds. Exit 42 carries REPAIR lines for confirmed failures. Setup failures, missing prerequisites, signals, timeouts, absent reports and other exits stop. The candidate still controls its own tests and can falsify evidence. Review those sources. Neither the pin nor the report is an attestation of test quality.

For the [benchmark retention exercise](desktop-benchmark.md#verify-a-staged-image), set `PROBE_ONLY=benchmark` and point `CARGO_TARGET_DIR` at the release builds. Run alone under the qualification lock. The fixture selects only benchmark, retains setup and the transition to exclusive measurement, and reads the verified summary again after teardown.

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

These probes do not certify the entire suite inventory, establish benchmark compliance or substitute for a full manual Run.

## Softpipe staging and requalification

At `70dee55`, offline staging on the Noble-compatible builder above took 94.210 seconds with no installed package changes. The full provisioning exercise took 112.227 seconds including refusal and receipt checks. It rejected a corrupt archive, a symlink to the genuine source and an existing destination before staging. The original distribution image and quality SDK retained their combined pin `d486a8662555ff80c7e5c86512108a4522e63fb7457af8533fdeda3bf741a6a2`. The new combined receipt was `e2a67c5faee55ab77698063cc9442c7a82fcf82938d0ebc276d8083f4bc4550c`. These are observations for this distribution and SDK. Review the receipt on your own Host.

All five new files matched the independent diagnostic build. All 52 other paths sharing the original swrast inode retained their bytes. Comparing all 13,240 paths to the diagnostic image found identical file contents, symlink targets and file modes. Only four directories differed. The diagnostic copy widened usr, usr/lib, usr/lib/x86_64-linux-gnu and its dri directory to 0775. Staging kept the original private 0700 modes. The receipts therefore differ. The diagnostic receipt cannot authorize the staged image.

Inside the new image, the dynamic loader's `--list` resolved all five libraries without LLVM. A Rust instrumented executable produced a profile that llvm-profdata merged and llvm-cov reported with the sample line covered. In separate offline namespaces with the existing optimized builds, Firefox passed four checkpoints in 15.362 seconds and installed WebKitGTK passed 17 in 49.038 seconds. The public service lifecycle exercise took 45.069 seconds. The no-op stopped with 78, 12/12 Python tests passed with verified evidence, concurrent endpoints, cancellation, restart and draft retention passed, and the missing Clippy driver stopped with 78.

The [replacement image exercise](visual-tests.md#compare-a-replacement-linux-image) used `80f9712`, its unchanged inventory and references, and the same prebuilt release and SDK as the original comparison. All ten independent clean trials passed 6/6 with zero changed pixels in 4.533–4.790 seconds of suite time each. All ten product faults returned 42 with the original changed-pixel counts, including both DOM-only faults. Wrong scale, missing reference, missing font and blank capture each returned 78. In the reserved Command, shifted-rail fixture `0cf95d8` returned 42 with 1,139 changed pixels in 19.036 seconds. A new Watch connection recovered the saved comparison after teardown. Corrected fixture `8bbc483` passed 6/6 in 15.517 seconds. The full exercise took 355.483 seconds including the shared lock queue. No references or thresholds changed.

These checks cover provisioning and focused regressions. The benchmark, cold candidate build and Full verification Workflow require separate qualification.
