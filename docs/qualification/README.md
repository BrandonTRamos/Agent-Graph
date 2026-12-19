# Linux Workflow qualification · #101

**Full verification runs only on request.** It tests a committed revision, with a separate human gate on every Run tests Attempt. Success records evidence for that Run. It grants no review, merge or installation authority. Implement feature still runs its own quality, frontend bundle, delivery and desktop checks plus the service binary and API library units. See [operation](../workflows.md#full-verification) and [fast delivery](../quality.md#delivery-verification).

## Reproduce

Use a trusted committed candidate and the [Linux Host, SDK, staged image and combined pin](../offline-tests.md). Use an unprivileged systemd user session, delegated cgroup v2 controllers, nested user namespaces, Python 3.12 with websockets, Node 22.24.0 and Rust 1.100.1. Keep other builds and benchmarks off the Host. All maintainers sharing it should use the same advisory lock. Use a private directory outside the checkout for logs. The extra negative tests in `manual-change` require room for a private copy of the image as well as the SDK.

Run the following in Bash. Set `harness` to this checkout's absolute path, and `sdk`, `image`, `pin` and `private` as above. Run from a clean checkout of the revision to measure. The external exercise clones committed HEAD. It never runs recursively as part of the suite.

```sh
set -eu
test -z "$(git status --porcelain)"
cargo build --offline --locked -p agent-graph-service
cp "${CARGO_TARGET_DIR:-target}/debug/agent-graph-service" "$private/agent-graph-service"
run_manual() {
    PROBE_ONLY="$1" flock /tmp/ag89-isolated-build.lock /usr/bin/time -v \
        python3 -IB "$harness/scripts/offline/acceptance.py" \
        "$private/agent-graph-service" "$sdk" "$image" "$pin" \
        > "$private/$1.log" 2>&1 &
    job=$!
    sample=0
    python3 -IB "$harness/scripts/offline/manual-resources.py" "$job" \
        > "$private/$1.resources" || sample=$?
    wait "$job"
    test "$sample" = 0
}
run_manual manual
run_manual manual-change
run_manual manual-matrix
run_manual lifecycle
```

- **manual** starts the shipped file on the registered Project. The peer uses the desktop socket to load, start and approve it, compares Watch with saved output, reconnects and checks the complete Run. It checks the exact groups and inventory pin, clean commit, Run, Workflow execution revision, Step, Iteration, Attempt and verified digest. The observer checks live order against final counts and durations, including the separate native build. Only desktop and Python may overlap.
- **manual-change** starts with another independent clean pass. It then commits one broken delivery assertion in the disposable Project and requests a fresh Run. Expect 42, a different digest and 13 NOT RUN records. A revert creates a third commit. Removing first Clippy and then WebKitWebDriver, separately, must stop before suite execution with 78 under the unchanged receipt. The original inputs remain untouched. Editing the saved Workflow afterwards must leave all four histories identical and start no Run.
- **manual-matrix** uses the real Workflow and launcher with [controlled reports](../../service/tests/fixtures/campaign.mjs). Each group fails once. An explicit retry of the first failure must stay failed and produce a fresh proof. Incomplete, skipped, stale, duplicate, malformed, interrupted, dirty and moved results must stop without a digest. The final synthetic pass checks routing only.
- **lifecycle** separately exercises concurrent namespaces, cancellation, service death, restart, lock release and draft preservation with the same supervisor. It also rejects a successful no-op and a missing SDK tool. No fixture changes the installed service, Host grants or settings.

The service, SDK selection, read-only checkout Command, Developer Command, locked builds, nested service, Firefox and installed WebKitGTK clients are real in the clean executions. The outer Workflow has no Agent, Review or GitHub Step. Watch must contain no session start. Commands have no Host credentials or external network. Nested delivery tests deliberately use scripted agents, loopback GitHub/CI and private Git remotes. The staged installation, display, bus and writable state are disposable. This provides no evidence of real account readiness, hosted checks, VM reboot, physical display performance or deployment. Candidate-controlled assertions still require source review.

## Review changes and evidence scope

The current minimum is **667 tests in 14 groups**. The [inventory](../../scripts/test-inventory.json) adds fast Node, Python classification and two parallel writer validation regressions and updates only the [Gate and Failure references](../visual-tests.md#gate-and-failure-review). The earlier measurements below apply only to their named commits. Record the final clean manual Run outside the checkout against the exact reviewed SHA. Committing the report would change that SHA.

At `c562faa`, full discovery matched the then-current 665-test inventory byte for byte. Delivery passed 76/76, the desktop coverage and layout mutation checks passed, and all five quality checks passed. The real SDK repair fixture took 283.41 seconds. ESLint blocked `132291a`. The API unit failure on `c2d56af` returned for repair after 28.099 seconds in Run tests. Only `4e72ca7` passed Run tests (9.682 seconds), received both scripted reviews and reached simulated publication. The follow-up at `8a5b1f6` also rejects an engine exit without a Node verdict, setup assertions and duplicate group names. These focused checks alone cannot certify the full Workflow.

The embedded launcher retains an independent progress allowlist and checks the saved evidence against the frozen plan. Its public diagnostics include only bounded, reviewed identifiers. Local diagnostics have a different disclosure boundary. Keep independent checks for workload schedules, visual assertions and resource budgets when changing their producers. The external resource sampler tolerates disappearing processes during teardown, while benchmark sampling requires a complete client tree.

At `7640e20`, the manual Run reached the installed desktop after completing all groups through Canvas, including the seven SDK cases. It stopped with exit 78 after 1,483.303 seconds in Run tests. No visual or benchmark group ran and no verified digest was issued. See [the interrupted journey and controlled exercise](../desktop-journeys.md#reload-and-json-readiness). The subsequent changes reject the offline launcher in new and frozen parallel writer validation, wait for editor interactivity, and preserve a bounded diagnostic location. The new writer checks bring the minimum to 667.

## Integrated measurements

On 18 December 2026 (US Eastern), both independent clean executions passed **663/663 in 14 groups** on `598460c3e1acf7142eadb7e64bc80987d66f9f01`. Each used a new service, state directory, private Workspace and build. Both had Run 1, Attempt 1 and Iteration 1 in their respective stores. The Workflow execution revision was `bfd431af2ac6946b1daebe65f593df1de1ce6716af03be6ef4236769e666b420`, the inventory SHA-256 was `fdef93db152f7e34ce2ba1fc70bb5ce029315ced17b7f7fb5f2d598bbbe2364c` and the combined receipt was `e2a67c5faee55ab77698063cc9442c7a82fcf82938d0ebc276d8083f4bc4550c`. No failed Run was retried to obtain these passes.

The [first exercise](manual.txt) used the candidate's harness. The [second](manual-change.txt) used the expanded external harness at `dff837b` from outside a clean clone of the same candidate. Its additional order and timing checks were also applied to the first saved Watch result. Both agreed with the reviewed counts and produced distinct verified digests. These files contain the bounded Command summaries. The underlying private reports expired with scratch. This evidence covers the specified candidate, before the additional acceptance assertions and documentation.

| Measurement | First | Second |
| --- | ---: | ---: |
| Whole clean Run, including approvals (s) | 1,580.875 | 1,588.550 |
| Read commit Command (s) | 0.040 | 0.075 |
| Run tests Command (s) | 1,580.038 | 1,587.406 |
| Cgroup memory peak (bytes) | 8,776,323,072 | 8,796,258,304 |
| Cgroup task peak | 309 | 308 |
| Sampled CPU (s) | 5,978.106 | 6,011.053 |
| Entire exercise wall (s) | 1,588.27 | 1,631.91 |

The second exercise wall includes the three additional negative Runs and a later Workflow edit. The following rows are in observed start order. Desktop and Python both started before either finished. Summing their times would double-count the overlap. The native release and automation builds occupy one separate interval.

| Group | Passed each | Limit (s) | First (s) | Second (s) |
| --- | ---: | ---: | ---: | ---: |
| delivery | 74 | 120 | 10.129 | 9.964 |
| desktop | 97 | 120 | 3.860 | 3.733 |
| python | 12 | 60 | 8.117 | 7.945 |
| quality | 32 | 900 | 187.033 | 180.746 |
| api | 3 | 900 | 70.261 | 75.795 |
| service | 302 | 1,200 | 149.015 | 148.463 |
| decisions | 26 | 1,200 | 209.782 | 210.170 |
| fuzz | 99 | 1,200 | 21.251 | 21.901 |
| stress | 2 | 900 | 22.453 | 23.039 |
| sdk | 7 | 3,600 | 526.233 | 528.853 |
| release build | — | 1,200 | 219.322 | 223.536 |
| canvas | 1 | 300 | 15.207 | 14.888 |
| installed | 1 | 900 | 49.028 | 49.065 |
| visual | 6 | 180 | 4.612 | 4.594 |
| benchmark | 1 | 300 | 76.565 | 76.674 |

Both installed journeys completed without the historical interruption. The 500-Step, 20-stream benchmarks ran last with no budget misses. First launches took 824.9 and 812.9 ms, with eight warm launches spanning 811.8–830.9 ms. Idle PSS measured 192.68 and 178.61 MB. Idle CPU was 0.133% each. Maximum input delays were 28 and 32 ms. Replay verified 2,240 and 2,260 events respectively.

The second service observed a new Run for bad commit `e0de129`, exit 42 in 20.923 s. Delivery passed 74/75 in 9.945 s and printed selector `995d1c83af699843`. No later group started. On reverted commit `c25ba1a` the missing SDK tool and missing driver stopped at receipt verification in 6.081 and 6.710 s respectively. Neither emitted repair advice or a digest. The saved edit started no Run and all four histories survived unchanged. Both disposable state trees disappeared, no sampled scope stayed populated and the source draft survived every check before teardown.

The [controlled matrix](controls.csv) took 190.13 s. All 14 injected failures returned 42. The deliberate retry failed again with a new digest. All eight invalid cases returned 78 without verified evidence. Only the complete synthetic report succeeded. The lifecycle exercise took 42.21 s. A successful no-op stopped in 6.490 s, 12/12 Python checks passed in 14.186 s including setup, concurrent endpoints and both teardown paths passed, and missing Clippy stopped in 6.366 s. All 34 sampled scopes across the four exercises had the specified limits and disappeared after teardown.

The added delivery assertion at `dff837b` caught a mutated Prepare pass that leaked passing TAP lines. The shipped version passed all 28 mapping and delivery guard cases. A separate local delivery check initially failed 3 of 74 cases in 10.107 s. Its empty HOME hid the Rustup toolchain and the disposable clone lacked the desktop TypeScript install. Direct diagnostics reproduced the missing Cargo default and two missing-module errors. Supplying the Rust 1.100.1 toolchain directory on PATH and installing and bundling the locked desktop from a private copy of the SDK npm cache produced 74/74 in 11.475 s with the same tests. Neither local invocation counted toward the two full Runs.

## Scope and budgets

The [A01–A13 matrix](../feature-tests.md#linux-acceptance-map) names the actual assertions and remaining live-only portions for each scenario. The [executable map](../../scripts/acceptance.test.mjs) checks all 13 mappings in delivery. Only a complete result for every owning group establishes that the mapped offline tests ran. See the [reviewed inventory and per-group limits](../feature-tests.md#baseline-and-environments) for exclusions, including four account-only tests. All seven normally ignored SDK tests run explicitly.

Each Run tests Command has 14,400 seconds, eight logical CPUs, 32 GiB memory, zero swap, 2,048 tasks, 24 GiB tmpfs and a 1 GiB file cap. The release build has 1,200 seconds. The [external sampler](../../scripts/offline/manual-resources.py) reads kernel peaks and cumulative CPU once per second and rejects surviving populated scopes. Last samples can miss teardown. GNU time measures the whole client exercise, excluding lock wait. Its maximum RSS is not aggregate memory. Every Command starts with a new target and scratch. Warm reuse is limited to the same candidate's builds, the SDK group's repeated Commands and the benchmark's four subsequent launches. Host file caches were not flushed. No other group may overlap the final exclusive benchmark. The [benchmark](../desktop-benchmark.md) also rejects busy or incomplete samples.

## Separate fast delivery evidence

The [SDK repair fixture](../../service/tests/github/implement.rs) exercises the actual Implement feature Commands without a full test image. In the recorded run at `28dad06`, ESLint stopped `18c4624` before build. Revision `630aaaa` passed quality and build but failed the API assertion in 24.837 s. Neither had reviews or writes. Only `1c7695b` passed the tests (15.050 s), received both scripted reviews on that SHA and reached one simulated push, PR and merge. Cleanup retained an unrelated draft. The [delivery guard](../../scripts/delivery.test.mjs) separately replays the same Rust assertion name through the shipped verdict and Prepare pass scripts with synthetic libtest rows. Feedback measured 221 bytes, including the rerun command and excluding passing TAP, quality and bundle logs. The SDK fixture checks actual Prompt inclusion and the 4,096-character bound.

At `6b41436`, two passes on one Workspace ran 112 Node and 23 Rust tests per pass. Quality, bundle and tests took 61.295/1.995/24.277 s cold and 14.456/2.176/1.960 s warm. Including setup and fingerprinting, the intervals to Review were 101.297 and 40.335 s. See the [original measurements and reproduction](../quality.md#quick-checks-with-rust-units-on-2026-12-18). These are separate from the manual suite. The [shipped definitions](../../.agent-graph/workflows/) and installation scripts contain no automatic full-test path.

## Earlier independent timing series

### Staged desktop · #99

At `a680cb09704fea7482a373a1288927c38d294662`, ten predeclared, independent clean trials passed on the staged image with no replacements. Each used a fresh clone, namespace, service and profile with the same read-only release binaries. The helper took 779.63 s, including 768.35 s of trials (mean 76.84 s, population SD 0.16 s). Locked npm install and bundle took 2.28 and 1.93 s. Cached-dependency workspace and automation rebuilds took 34.21 and 20.14 s. Peak busy CPUs were 0.215 at baseline and 2.519 during measurement.

| Metric | Ten staged trials |
| --- | --- |
| First / warm launch | 818.7–875.9 / 800.0–843.9 ms |
| Idle PSS / summed RSS | 192.06–193.36 / 318.70–320.26 MB |
| Idle CPU | 0.100–0.166% of one core |
| Pan / zoom | 194.76–215.23 / 150.91–192.85 changed frames/s |
| Input median / p95 / worst across 700 samples | 14–17 / 23–27 / 32 ms |
| Primary window rate | 95.60–106.57 events/s |
| Replay / unchanged card redraws | 2,260 verified events per trial / 0 |
| Peak settled PSS / RSS | 426.69 / 547.11 MB |
| Largest increase from first close | 109.40 MB for each |
| Peak threads / descriptors | 66 / 80 |

The [ten raw results](benchmark/) retain counters and timings. Check the original digests and re-evaluate from the repository root with the locked Node. For fresh data use the [staged-image exercise](../desktop-benchmark.md#verify-a-staged-image). The earlier [diagnostic trials](../desktop-benchmark.csv) include 8 failures and 2 inconclusive results on the distribution image and 9 passes and 1 inconclusive on diagnostic softpipe. Neither series qualified the staged image.

```sh
(cd docs/qualification && sha256sum -c benchmark.sha256)
node --input-type=module - <<'JS'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { verifiedBenchmark, summary } from './scripts/feature-tests/benchmark.mjs'
for (let i = 1; i <= 10; i++) {
  const file = String(i).padStart(2, '0') + '.json'
  const { head, seconds, result } = JSON.parse(readFileSync('docs/qualification/benchmark/' + file))
  assert.equal(head, 'a680cb09704fea7482a373a1288927c38d294662')
  assert.equal(result.status, 'PASS')
  assert.equal(result.exit, 0)
  assert.deepEqual(result.passed, result.expected)
  assert.deepEqual(result.executed, result.expected)
  assert(verifiedBenchmark(result))
  console.log(i, seconds, summary(result.measurements))
}
JS
```

### Commands · large-tree cleanup

[All observations](commands.csv) include the old controls, timing probes, lost-Watch control and full target. At `119f28f`, the unpinned reference passed in 10.74 s while both pinned controls failed at the five-second receive in 11.47 s total each. At `2728ab3583023de10ce537f9c3df42ab353f7eed`, all ten independent loaded runs passed without retries, 42.37–47.20 s, median 43.86 s, sum 441.50 s. Five concurrent pairs took 221.12 s including load and used 259.01 CPU seconds. The highest individual maximum RSS was 27,420 KiB. The full ordinary target separately passed 41/41 in 86.44 s with five opt-ins ignored. Dropping every cleanup completion in a private client caused the intended receive timeout in 92.66 s. Only the affected operations share the 90-second deadline.

Reproduce the [large-tree regression](../feature-tests.md#large-dependency-tree-regression) with a clean temporary HOME and TMPDIR for each test, one competing load per pinned CPU and a 180 s process guard. Use five fixed pairs on two permitted CPUs (20 and 21 here), terminating each load when its test ends. Preserve every result. The [stress](../feature-tests.md#concurrent-service-stress-96) and [visual](../offline-tests.md#softpipe-staging-and-requalification) ten-run series are also scoped to their own revisions.

## Superseded delivery trials

The [nine old candidate records](superseded.csv) are historical only. Group cells give passed/expected and milliseconds. Blank means no completion. Trial 1 stopped after the deliberate assertion and three FIFO failures. Trial 2 reached an incomplete installed journey after 25.954 s with no checkpoint. Ten separate prebuilt diagnostics (48.410–48.952 s) and a traced cold build (49.205 s) passed. The original cause is unresolved. The integrated changes create a real FIFO without the missing utility and preserve the next known desktop checkpoint on interruption. Trial 3 passed 661/661 on one corrected candidate. A later commit stopped during decisions at 11/26 on the requested scope change, exit 78 with no digest. No old end-to-end delivery succeeded. None of those results counts as manual qualification.
