# Linux desktop benchmark for Full verification

The [benchmark](../scripts/benchmark.py) runs the installed WebKitGTK client against a disposable service and a simulated Watch producer. The [budget evaluator](../scripts/feature-tests/benchmark.mjs) checks every observation. The same code runs at standalone measurement, suite ingestion and report verification. A terminal line alone cannot certify a benchmark.

## Reproduction

Use an account-free Linux test machine with the [offline prerequisites](offline-tests.md). Build the locked Vite production bundle, release workspace and separate release automation client as in [desktop journeys](desktop-journeys.md). Keep the target private. Use a clean commit and close other resource-heavy jobs.

```sh
node scripts/feature-tests.mjs --local benchmark
node --test scripts/benchmark.test.mjs scripts/feature-tests.test.mjs
```

The first command measures one candidate in the current environment. The local runner provides no isolation of its own. The second exercises the evidence contract, including a controlled passing trace, one 100 ms response among faster inputs, 299 changes over five seconds, retained resources, missing counters, contention, insufficient throughput, missing streams, Replay loss and a marker-only program. The fixture traces establish evaluator sensitivity. Only the installed suite can contribute benchmark evidence to the Workflow.

For maintainer qualification of trusted source with the reviewed read-only Linux image and prebuilt release target, use a new results path outside the checkout and one private lock file shared with other local jobs.

```sh
python3 -IB scripts/qualify_benchmark.py "$image" "$results" "$lock"
```

The [qualification script](../scripts/qualify_benchmark.py) runs ten independent clean clones in new bubblewrap namespaces with private PID trees, loopback, Xvfb, D-Bus, data, home and scratch. Each trial uses the same read-only release target and a new service, driver and browser profile. It saves the local group and revision privately. The first trial includes first-use costs and later trials can benefit from warm file caches. No kernel caches are dropped. Ten trials are a maintainer exercise. Each candidate pays for one complete suite, capped at 300 seconds including discovery and teardown. Neither local path exercises the outer service Command's image receipt, syscall policy, resource scope, reviewers or publication.

## Measurement contract

- **Isolation.** The offline build and ordinary suites hold a shared advisory lock on the image's Xvfb inode. The common runner requires benchmark last, releases the shared descriptor and starts the benchmark with an exclusive nonblocking lock on that same inode. Contention stops the Command. The lock spans private mounts of the same image. Separate images and unrelated workloads need external scheduling. The local qualification lock serializes one whole trial at a time with cooperating jobs.
- **Conditions.** Before staging, require a two-second Host sample of at most one busy logical CPU. Sample again every second through teardown, allowing up to three busy CPUs including the client, producer and X server. Use Linux aggregate user, nice, system, IRQ, soft IRQ and steal ticks per clock frequency and wall second. For every interval require CPU pressure at most 5% and memory pressure at most 0.1% of wall time, using deltas in proc pressure “some” totals. Reject missing samples, invalid counters, long gaps and unsupported environments. These checks detect contention without attributing every cycle to a specific tenant.
- **Display and build.** Stage the release binaries and verify the production executable refuses remote control. Only the disposable installation gets the automation client. Its own probe requires release profile, optimization level 3, disabled debug assertions and X11 without DRI3. Use the shell's normal DMA-BUF fallback with no renderer override. Xvfb runs at 1280 × 1024, 24-bit depth and 96 DPI. Check 1080 × 740 CSS pixels and scale 1 in each cycle.
- **Launch.** Start timing immediately before creating a WebDriver session with the service already ready. Require Connected, Dashboard and Workflows, click Workflows and wait for the enabled primary action. The first process uses empty application state and four new processes reuse the profile. Every launch must take strictly less than two seconds.
- **Idle.** Return the fifth client to Dashboard and settle for five seconds. Collect seven samples five seconds apart without WebDriver polling. Require the same client tree throughout, identified by PID, start tick and name. Include every WebDriver descendant, including the shell, WebKit network and content processes. Record the service separately and exclude the driver, service, X server and producer. Compute elapsed client user and system ticks divided by clock frequency and actual elapsed wall time, below 1% of one core.
- **Memory.** Average the seven tree sums in decimal MB, converting Linux smaps_rollup KiB to bytes first. Following [Linux acceptance](acceptance.md), apply the strict 200 MB budget to proportional set size (PSS). PSS apportions shared pages among mapping processes. A private image can therefore cost more than a workstation sharing distribution libraries. Report summed RSS separately because each mapping counts shared pages in full. ADR 0021 leaves the accounting convention unspecified.
- **Load.** Stop the service and launch a fresh client. Send a complete 500-Step Workflow with each Watch frame. Verify 500 distinct ordered Step cards, 500 drawn paths including the start connection, and 20 running Steps. Send one distinct message per active Step every 200 ms, nominally 100 events/s. For every measured window require 20 distinct streams per batch and a count within 1.1 batches of five times wall seconds, allowing partial batches at the boundaries. Compute actual events per second from completed sends and duration. The scripted producer isolates client behavior from [Coordinator stress](feature-tests.md).
- **Motion.** Drive pointer dragging and Ctrl-wheel zoom through the graph pane for at least five seconds each. Count only animation opportunities with changed horizontal translation or scale, respectively. Require at least 60 changes per elapsed second independently. These are WebKit rendering opportunities on a virtual screen. Physical display scanout and hardware input latency remain unmeasured.
- **Input.** Alternate Alt+Down and Alt+Up with 100 ms between samples. Time through the frame after observing the expected visible inspector heading. Measure 30 selections and eight more during each of five cycles. Report all 70 measurements, median, nearest-rank p95 and maximum. Every observation must be below 100 ms. Require zero unchanged card redraws during a separate three-second streaming window.
- **Cycles.** In one client, open the Run, monitor streams, switch Steps, pause the producer at a known frontier, verify the exact sequence and message of every row in all 20 timelines, compare the Replay range with the total sent, close the tab and settle for two seconds. Keep all previous events. After every close require stable client process membership and apply both growth and absolute ceilings. Closing the installed client waits on process identities. A later faster or smaller sample cannot cancel a failure.
- **Verdict.** Missing or inconsistent measurements stop with setup status 78. A complete budget miss, redraw or lost event produces a verified failure (42) and a focused replay command. The local evidence file includes counters, windows and individual samples. The service retains a bounded summary and digest before disposing of the namespace. Candidate-controlled code still requires review.

## Calibration

Two diagnostic five-cycle executions on the same image and release client exercised the streaming and close workload before qualification. These focused probes omitted the idle window. Values below are total tree MB after each close.

| Probe | PSS by cycle | RSS by cycle | Threads | Open descriptors |
| --- | --- | --- | --- | --- |
| 1 | 299.81, 344.24, 377.97, 387.18, 386.62 | 461.19, 505.72, 539.45, 548.66, 548.09 | 66 | 81–82 |
| 2 | 290.70, 297.00, 307.95, 363.23, 405.76 | 451.08, 457.45, 468.49, 523.77, 566.31 | 66 | 81–82 |

Peak growth over first close was 115.07 MB PSS and 115.23 MB RSS. The gate caps each increase at 120 MB and caps absolute settled PSS/RSS at 440/610 MB. Allow at most four additional threads and three additional file descriptors, with ceilings of 80 and 96. These limits include the growing activity history and allocator caches. They detect large increases or accumulation over repeated opens. Five cycles cannot exclude small or long-term leaks.

## Verify a staged image

A diagnostic renderer experiment and a separately staged image have distinct identities. Use a clean committed checkout and the private release target. Set `image`, `sdk` and `pin` to the reviewed absolute image and SDK directories and the approved combined digest string. Set `lock` to the same absolute lock path other jobs use.

```bash
PROBE_ONLY=benchmark flock -x "$lock" python3 -IB scripts/offline/acceptance.py \
  "$CARGO_TARGET_DIR/release/agent-graph-service" "$sdk" "$image" "$pin"
```

The [focused probe](../scripts/offline/acceptance.py) copies the SDK to disposable service state, commits the prebuilt binaries and benchmark-only inventory in a private clone, and invokes the actual reserved Command. It retains the build lock and preflight, skips compilation and executes the real runner and evidence checks. A new Watch connection checks the saved result after teardown. This probe must pass independently. It cannot replace any trial. Release the outer file lock before using the ten-trial helper, which acquires it internally.

## Local observations

The two diagnostic sets used the same release candidate `5488513` on a single Intel Core Ultra 7 155H Linux Host with 22 logical CPUs. Locked tools included Rust 1.100.1, Node 22.24.0 and WebKitGTK 2.52.6. A private target seeded with dependency artifacts took 35.74 s to rebuild the original workspace and 20.48 s for automation. Rebuilding the candidate took 30.80 s and 20.98 s respectively, plus the locked frontend install and bundle. These are cached dependency builds.

Each image had ten scheduled trials. The [raw measurement table](desktop-benchmark.csv) retains all twenty outcomes. The first three distribution trials completed before the supervisor began yielding the external lock for one second between jobs to let other queued jobs run. Remaining trials used the identical function and commit. No measurements were interrupted or replaced. Time excludes the external queue. Pipe-separated fields list per-process data in PID order, input samples in execution order, windows in pan, zoom, input, redraw and five-cycle order, and settled data in cycle order. The private reports retain the underlying seven counter snapshots. Inconclusive trials have no verified measurements.

| Measure | Distribution image (v7) | Diagnostic software-only Mesa (soft) |
| --- | ---: | ---: |
| Pass / fail / setup | 0 / 8 / 2 | 9 / 0 / 1 |
| Total trial time | 771.36 s | 769.06 s |
| Mean complete trial ± population SD | 77.08 ± 0.20 s | 76.91 ± 0.18 s |
| Empty-state launch | 862.90–885.45 ms | 817.68–865.16 ms |
| Warm launches | 846.15–921.73 ms | 806.74–863.67 ms |
| Mean idle PSS ± population SD | 226.43 ± 0.46 MB | 188.82 ± 0.19 MB |
| Summed idle RSS | 392.48–396.45 MB | 304.56–306.44 MB |
| Idle CPU | 0.067–0.166% | 0.067–0.133% |
| Pan, changed frames/s | 188.65–226.80 | 196.24–224.38 |
| Zoom, changed frames/s | 154.48–196.40 | 152.39–198.80 |
| Largest visible response | 34 ms | 34 ms |
| Peak settled PSS / RSS | 411.11 / 572.74 MB | 382.23 / 493.20 MB |

**Neither diagnostic set achieved ten passes.** Ranges and variability describe only the eight and nine complete trials. Every complete distribution trial missed the idle PSS limit. The private image maps distribution libraries separately from the Host. The original release probe measured 226.82 MB PSS. Mesa's Gallium and LLVM mappings accounted for approximately 48 MB. Forcing Skia CPU rendering, disabling compositing or selecting softpipe on the LLVM-linked distribution build retained the large mappings. Removing EGL broke WebKit startup. The [separate Mesa build](offline-tests.md#softpipe-staging-and-requalification) removed the LLVM dependency while retaining the installed UI and EGL.

Distribution trials 1 and 3 and diagnostic softpipe trial 1 returned 78. Distribution trial 3 also overlapped a seven-second SDK receipt read outside the advisory lock from 17:47:27 to 17:47:34 ET and cannot establish exclusive conditions. Subsequent receipt reads used the lock. The initial runner discarded inconclusive counters. A separate run caught 0.334% memory pressure in one second. A parallel Host counter observer measured 3.23 busy CPUs during softpipe trial 1, including benchmark work. Its windows were offset from the runner's, so neither observation proves which check rejected a specific discarded result. The updated local runner identifies lock, renderer and contention errors without forwarding raw diagnostics.

**Staged image.** The five software renderer hashes match the separately staged image. Four parent directories have stricter 0700 modes there, yielding a different combined receipt. The diagnostic directory cannot stand in for the staged image and SDK. With staged digest `e2a67c5faee55ab77698063cc9442c7a82fcf82938d0ebc276d8083f4bc4550c`, the reserved Command on fixture `22dc5f2` using the prebuilt candidate passed in 84.206 s, including 76.608 s of suite time. It reported 192.97 MB PSS, 319.75 MB RSS, 0.133% CPU, 201.52 fps pan, 170.53 fps zoom and 24 ms maximum input delay. It verified 2,260 events.

After merging integration through `aac72f1`, revision `8aea934` passed 48 focused contracts in 6.894 s, 68 delivery tests in 9.387 s and Workflow validation. The release workspace and automation rebuilds took 27.43 s and 19.24 s. The committed staged probe on disposable fixture `4454ce9` verified the same result after teardown. It took 84.563 s including 76.624 s in the benchmark. Launches took 832.3, 825.8, 832.7, 835.0 and 837.6 ms. Idle use was 192.91 MB PSS, 319.49 MB summed RSS and 0.100% CPU. Pan changed 960 of 973 frames (191.88 fps) and zoom changed 757 of 780 (151.31 fps). Input median, p95 and maximum were 14, 23 and 29 ms. The primary measurement windows received 99.8, 99.9, 96.1 and 99.7 events/s and the client verified 2,260 events.

The [subsequent Linux qualification](qualification/README.md) records ten independent staged-image trials with raw counters and two separate complete Full verification Runs. Measurements apply to this Host and image.
