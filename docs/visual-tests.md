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
| Gate | Switch to light theme at 712 × 811. Type a reason and tab through Reject to Approve. Require enabled, named, unobscured buttons and visible keyboard focus. No decision is submitted. |
| Reviews | Keep the light theme. Require both independently named review controls and both current actions. |
| Failure | Return to charcoal. Check the failed Step, assertion text and diagnostic output. |
| Replay | Step back before the failure. Check event navigation and absence of the future diagnostic. |

The desktop size is 1120 × 864. Pin CSS and PNG dimensions, scale 1, UTC, C.UTF-8, the fixture clock and the exact WebKitGTK 2.52.6 library, driver and resolved font bytes. The reviewed image also fixes font aliases, icons and software rendering dependencies. Disable CSS animations, transitions and caret blinking. Wait for font readiness and paint turns. No pixel masks. Compare every decoded RGB pixel at native resolution. Any differing channel changes that pixel. Zero changed pixels allowed. DOM checks independently cover visible routes, card overlap, labels, control names, hit testing and focus. The return rail's left edge allows half a CSS pixel for fractional layout. These checks do not exercise a screen reader.

## Inspect a failure

The private report holds per-frame counts and assertion codes. The first failing frame also contributes one 96 × 64 RGB comparison centered on the first changed pixel, clamped to the viewport. For geometry-only failures with identical pixels, the center crop and an empty difference are expected. The isolated launcher retains the two raw crops as a single fixed-size hexadecimal Pixels-v1 record in Command stdout. No arbitrary file, path, PNG metadata, DOM or browser logs are exported. The Workflow removes the record from repair feedback. Use only synthetic inputs. The candidate controls the harness, so review it as code.

Save the Attempt's stdout as plain text, or use the local log. Run the following with a new output directory after the original environment has gone away.

```sh
node scripts/visual/artifacts.mjs "$private/comparison" < "$private/visual.log"
```

Open expected.ppm, actual.ppm and difference.ppm. Red marks differing pixels. The decoder supplies all headers and names and refuses malformed or repeated records. The original crops alone suffice to reconstruct the difference.

## Review intentional changes

References in [webkit-v1](../scripts/visual/webkit-v1) are proposed review assets. Accept them only through explicit maintainer review of the images, assertions, [inventory](../scripts/test-inventory.json) and Workflow digest together. No command grants approval. Verification does not generate, overwrite or update references.

For a planned change, run `sh scripts/smoke.sh --visual-proposals "$private/new-gallery"` separately on the intended source in the pinned environment. Use an absent directory outside the checkout. Compare each proposal against the previous image, design and affected user actions. Resolve unexpected differences before selecting individual replacements. Document the reason and source revision. Use a new version for incompatible fixture or renderer changes. Each identity includes the actual PNG SHA-256, so replacing a file alone stops the group. Review the discovery diff and update both pins as described in [Candidate test evidence](feature-tests.md). Start a fresh Run. A previous Run retains its frozen digest.
