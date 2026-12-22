# Installed visual comparisons

The `visual` group uses the installed WebKitGTK automation client, a private X server, a private session bus and synthetic data. It never invokes a model. The design gallery and Firefox preview remain useful for authoring. Their renderings cannot qualify the installed client. See [Desktop journeys](desktop-journeys.md) for the two release builds and [Offline Linux tests](offline-tests.md) for the isolated Command. The separate benchmark must have exclusive resources.

## Reproduce

With a trusted clean commit and the reviewed Linux image, run the following inside a disposable environment after both builds.

```sh
node scripts/feature-tests.mjs --local visual > "$private/visual.log"
```

Use a private directory outside the checkout. A replay prefix selects the whole ordered session so the same interactions precede the failure. Six measured frames, a terminal record after client teardown, the subprocess exit and the independently verified evidence must agree. Missing or changed references, an unavailable renderer, missing fonts, an invalid capture or incomplete evidence stop verification (78). A measured regression returns 42. The ceiling is 180 seconds excluding builds. Local diagnostics cannot authorize Review.

| Frame | Fixture and expectation |
| --- | --- |
| Edit | Load the [gallery Workflow](design/workflow-editor.workflow.json) as a Global Workflow in a disposable service. Select Run tests. Check the Loop return rail, fork, labels and connections. Never run the Workflow. |
| Large | After stopping that service, launch against a private Watch socket. Inspect 500 Steps and a deliberately overlong name. Require the full accessible name and description. |
| Gate | Switch to light theme at 712 × 811. Type a reason and tab to Approve and continue. Require a single visible line for Reason (required), enabled, named, unobscured buttons and visible keyboard focus. No decision is submitted. |
| Reviews | Keep the light theme. Require both independently named review controls and both current actions. |
| Failure | Return to the dark theme. Check the failed Step, assertion text and diagnostic output. |
| Replay | Step back before the failure. Check event navigation and absence of the future diagnostic. |

The desktop size is 1120 × 864. Pin CSS and PNG dimensions, scale 1, UTC, C.UTF-8, the fixture clock and the exact WebKitGTK 2.52.6 library, driver and resolved font bytes. The reviewed image also fixes font aliases, icons and software rendering dependencies. Disable CSS animations, transitions and caret blinking. Wait for font readiness and paint turns. No pixel masks. Compare every decoded RGB pixel at native resolution. Any differing channel changes that pixel. Zero changed pixels allowed. DOM checks independently cover visible routes, card overlap, labels, control names, hit testing and focus. The return rail's left edge allows half a CSS pixel for fractional layout. These checks do not exercise a screen reader.

## Inspect a failure

The private report holds per-frame counts and assertion codes. The first failing frame also contributes one 96 × 64 RGB comparison centered on the first changed pixel, clamped to the viewport. For geometry-only failures with identical pixels, the center crop and an empty difference are expected. The isolated launcher retains the frame name, crop origin and two fixed-size hexadecimal RGB crops in one Pixels-v1 record in Command stdout. No arbitrary file, path, PNG metadata, DOM or browser logs are exported. Full verification keeps this evidence in the Attempt and sends nothing to an agent. Use only synthetic inputs. The candidate controls the harness, so review it as code.

Save the Attempt's stdout as plain text, or use the local log. Run the following with a new output directory after the original environment has gone away.

```sh
node scripts/visual/artifacts.mjs "$private/comparison" < "$private/visual.log"
```

Open expected.ppm, actual.ppm and difference.ppm. Red marks differing pixels. The decoder supplies all headers and filenames. Before creating the output directory, it requires exactly one complete record with a known frame name. The last valid top-left coordinate is (616, 747) for Gate and (1024, 800) for desktop frames. Older records without a frame name cannot identify the viewport and are rejected.

## Review intentional changes

References in [webkit-v1](../scripts/visual/webkit-v1) are proposed review assets. Accept them only through explicit maintainer review of the images, assertions, [inventory](../scripts/test-inventory.json) and Workflow digest together. No command grants approval. Verification does not generate, overwrite or update references.

For a planned change, run `sh scripts/smoke.sh --visual-proposals "$private/new-gallery"` separately on the intended source in the pinned environment. Use an absent directory outside the checkout. Append frame names to propose only those frames. The other frames must still match their references and pass geometry checks. Compare each proposal against the previous image, design and affected user actions. Resolve unexpected differences before selecting individual replacements. Document the reason and source revision. Use a new version for incompatible fixture or renderer changes. Each identity includes the actual PNG SHA-256, so replacing a file alone stops the group. Review the discovery diff and update both pins as described in [Candidate test evidence](feature-tests.md). Start a fresh Run. A previous Run retains its frozen digest.

## Gate and Failure review

At `6da0568`, the installed client was rebuilt with the locked frontend and both release builds. The combined Linux image and SDK receipt was `e2a67c5faee55ab77698063cc9442c7a82fcf82938d0ebc276d8083f4bc4550c`. The separate command `sh scripts/smoke.sh --visual-proposals "$private/new-gallery" gate failure` produced just two proposals. The remaining four views matched their original references. Both proposals were inspected at native size. Gate keeps Reason on one line with the input and both actions visible at 712 × 811. Failure now shows the test starting at 09:33:27 and ending at 09:33:28, consistent with both Activity rows and the one-second duration. Replay remains at the earlier event.

The new geometry check detected the old wrapping with zero pixel differences against the previous reference. At `4c23463`, ten independent clean calibrations matched all six frames exactly (4.553–4.818 seconds per suite). All eleven injected regressions returned 42. Restoring the broken Reason layout alone changed 22,269 pixels and failed the labels check. Blank, wrong scale, missing font and missing reference each stopped with 78. The reserved Command detected a shifted rail, retained its comparison after teardown and passed all six frames on the corrected fixture. These are proposals for independent review.

## Text size and contrast review

[Issue #109](https://github.com/BrandonTRamos/Agent-Graph/issues/109) raises body text to 15 px, sets a 13 px minimum and outlines inputs, buttons and cards at 3:1 contrast or better. That intentionally changes all six frames. Before the change, the pinned image matched all six previous references with zero changed pixels. Each proposal was compared with its predecessor at native size. Larger text, wider and taller cards, stronger outlines and the resulting reflow are the only differences. Edit opens at 107% instead of 113% to fit the taller graph, which moves the return rail's left edge from 609.7 to 614.1 px. The other geometry checks are unchanged. After #107, #108 and #112 landed, all six frames were regenerated and compared again with those tickets' references. These are proposals for independent review.

## Calibration and sensitivity

On trusted source with a private target containing the two release builds, run these maintainer exercises with exclusive access to the machine. The diagnostics create a new clone, namespace, home, X server, bus, service and driver for every trial. The build target and image are read-only. Each invocation stops on the first unexpected outcome. These measurements do not qualify a Workflow Attempt.

```sh
python3 -IB scripts/visual/calibrate.py "$image" clean
python3 -IB scripts/visual/calibrate.py "$image" faults
PROBE_ONLY=visual python3 -IB scripts/offline/acceptance.py \
  "$CARGO_TARGET_DIR/release/agent-graph-service" "$sdk" "$image" "$pin"
```

Use a fault name instead of `faults` to reproduce one trial. The maintainer script changes only a disposable clone or its namespace. It never accepts a replacement image. Direct diagnostics use bubblewrap without the full service's cgroup and syscall checks. The last command uses the reserved offline Command.

The proposed references came from the unmodified installed desktop at `a6b4006` in the reviewed Linux image with combined image and SDK receipt `d486a8662555ff80c7e5c86512108a4522e63fb7457af8533fdeda3bf741a6a2`. The initial 640-pixel diagnostic lost native focus when the Xvfb pointer fell outside the window. The gallery's 712 × 811 narrow size kept focus on Approve after two Tab presses. The Replay arrow, decision and reviewer controls require a minimum 24 × 24 button. Hit-test the arrow and activate it to restore the failure.

With dependencies copied into a private Cargo target, the locked desktop install took 2.435 s, bundling 2.182 s, the optimized workspace build 36.879 s and the automation build 20.690 s. Relinking the service with the revised embedded launcher took 64.982 s including dependencies for that package selection. These are warm measurements excluding lock wait.

At `ae0cdad`, ten consecutive independent clean invocations measured 4.680, 4.827, 4.799, 4.692, 4.621, 4.818, 4.735, 4.718, 4.724 and 4.843 seconds of suite time (56.985 s total with clone and namespace setup). All 60 frames matched exactly. No outliers discarded or retries. The direct shifted-rail exercise returned 42 in 4.807 s. In the real Command, disposable fixture `be8cbeb` returned 42 in 12.536 s including 4.859 s of suite time. A new Watch connection recovered the same saved Attempt and all three inspectable images after teardown.

At `cf7d450`, independent injections in temporary clones produced the following measured failures. Each returned 42, preserved a decodable comparison and left the other five frames unchanged. The last two require DOM checks even when screenshots match.

| Fault | Detected by | Changed pixels | Suite seconds |
| --- | --- | ---: | ---: |
| Return rail shifted 8 px | rail | 1,139 | 4.906 |
| Clipped Approve button | approval | 146,684 | 4.981 |
| Charcoal instead of light | theme | 511,056 | 5.074 |
| Missing reviewer action | reviewers | 49,226 | 4.870 |
| Hidden outline | focus | 512 | 4.833 |
| Missing connector | edges | 108 | 4.834 |
| Overlapping cards | overlap | 51,480 | 4.839 |
| Clipped label | labels | 803 | 4.906 |
| Card hidden from accessibility | controls | 0 | 4.932 |
| Transparent overlay on Approve | approval | 0 | 4.718 |

The original blank fault hid the body with CSS but left the modal rendering unchanged. That trial failed the sensitivity exercise because the visual group returned 0. The corrected injection substitutes an opaque black PNG from a viewport-sized canvas at the screenshot boundary.

At `19512db`, the blank capture, wrong scale, missing reference and missing font each stopped with 78 and its own expected setup code (2.507, 23.443, 0.096 and 0.556 seconds respectively including namespace startup). The scale fault exposed slow shutdown during a failed Watch measurement. The fixture now closes the client before the Watch server on every exit. Delivery passed 58/58 including A01–A13 in 8.950 s at `a177430`. The service validated the Workflow.

The reserved Command exercise at `19512db` used the same prebuilt release in two new disposable commits. Shifted fixture `bc14265` failed with 42 after 4.825 s of suite time (12.266 s Command). Saved comparison reconstruction passed after teardown. Corrected fixture `2c25a63` passed 6/6 with no crop in 4.785 s (12.828 s Command). This exercise isolates the visual group and omits compilation inside the Command. It does not certify the complete Full verification Workflow, a cold build or the performance benchmark.

## Run status icons for #107

Large, Gate, Reviews, Failure and Replay replace the status dot in the Run header and inspector with the status icon the graph already draws, so no status is told by color alone. Each frame differs from its former reference by 188 to 216 pixels, all inside those two icons. Edit is unchanged. Cards and reviewers are now named by everything they show, so the checks read their visible text instead of an `aria-label`.

## 24-pixel targets for #108

All six frames change. Icon buttons grow to 24 × 24 pixels, which moves the Run title and inspector status by 8 pixels and widens the footer's Run tabs. The footer is one pixel taller, so the fitted graph shifts by a pixel or less. The Loop tag is 24 pixels tall (28 after #109's larger text) and the Replay bar grows with its arrows. The Replay arrows now meet the same size check as other controls.

## Theme control for #110

Every frame except Edit, whose dialog covers the footer, changes only there: a System, Light and Dark choice replaces the sun and moon button. The footer keeps its height. A new installation now follows the system, so the session chooses Dark before the first frame.

## Compare a replacement Linux image

Keep the source commit, references, inventory, release binaries and SDK fixed for both images. Stage the alternative in a separate private directory per [Offline Linux tests](offline-tests.md). Review its receipt independently. Do not update Host settings, regenerate references, change tolerances or reuse an old receipt for a different tree. Use the original clean checkout from the measurement, a private release target and the matching Node 22.24.0. Set `image`, `sdk`, `pin` (the reviewed combined digest string) and `CARGO_TARGET_DIR` to the inputs for that trial. Repeat this block separately with each image and its corresponding pin.

```bash
(
  set -eu
  umask 077
  exec 9>/tmp/ag89-isolated-build.lock
  flock -x 9
  test -z "$(git status --porcelain)"
  git rev-parse HEAD
  sha256sum scripts/test-inventory.json scripts/visual/webkit-v1/*.png
  python3 -IB - "$image" "$sdk" "$pin" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "service/src/execution")
from offline import receipt
if receipt(Path(sys.argv[1]), Path(sys.argv[2])) != sys.argv[3]:
    raise SystemExit("Image and SDK receipt mismatch")
PY
  python3 -IB scripts/visual/calibrate.py "$image" clean
  python3 -IB scripts/visual/calibrate.py "$image" faults
  PROBE_ONLY=visual python3 -IB scripts/offline/acceptance.py \
    "$CARGO_TARGET_DIR/release/agent-graph-service" "$sdk" "$image" "$pin"
  git diff --exit-code HEAD -- scripts/test-inventory.json scripts/visual/webkit-v1
)
```

Require ten 6/6 passes with zero differences, all expected fault outcomes and both Command verdicts. A different driver, WebKitGTK library or resolved font is an environment change requiring separate review. A different Mesa package alone must still match the original PNGs. A failed comparison stops requalification. No image is promoted by this exercise.

## Approval panel (#112)

Gate shows the new approval panel: the question, the paused Run, the requested action, the effect of each choice, a required reason and buttons named by what they do. The graph starts lower by the height the panel gained. The other five frames match their references. The reason check now requires the full "Reason (required)" label on one line before the field.

## Run sentences (#113)

Large, Reviews, Failure and Replay gain a line under the Run header that says what the Run is doing or where it stopped, so the graph and inspector start lower by its height. Gate omits the line because its decision panel already asks the question. In all five, the count above the graph reads "steps done". These synthetic Runs have no frozen Workflow, so the count has no total. Edit is unchanged.

## What happens next (#114)

Failure's "Next Step" heading reads "What happens next". Only the heading's pixels differ, 1,083 in all. The other five frames match their references: their Steps have no frozen routes and no route on record, so the section stays out.

## Step ID and Host in Details (#106)

A Step's header no longer shows its ID and Host, which stay under Details. In Large, Gate, Reviews, Failure and Replay the inspector below the title moves up by that line. Edit is unchanged.
