#!/usr/bin/env node
// Write PNGs of the real canvas from the service-free preview with headless
// Firefox. Run after `npm --prefix desktop ci`:
//
//   node scripts/canvas_screenshots.mjs [output directory] [--all]
//
// The default output directory is docs/design/screenshots. --all also draws
// the canvas of every example for review. Set FIREFOX to choose the browser.
import { spawn } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { firefox, repo, startPreview } from "./canvas_preview.mjs";

const args = process.argv.slice(2);
const output = resolve(
  args.find((a) => !a.startsWith("--")) ??
    join(repo, "docs/design/screenshots"),
);

// Name, preview query and CSS viewport size. The editor shots match the
// mockup screenshots' viewports.
const shots = [
  [
    "workflow-editor-canvas.png",
    "file=workflow-editor&select=review:reviewer:0",
    1120,
    864,
  ],
  [
    "workflow-editor-canvas-narrow.png",
    "file=workflow-editor&select=review:reviewer:0",
    712,
    811,
  ],
  [
    "canvas-implement-feature.png",
    "file=implement-feature&select=implement",
    1120,
    864,
  ],
  [
    "canvas-implement-feature-full.png",
    "view=canvas&file=implement-feature",
    640,
    1500,
  ],
  ["canvas-issue-to-pr.png", "view=canvas&file=issue-to-pr", 640, 1500],
  ["canvas-parallel.png", "file=parallel&select=delivery", 1120, 864],
  // Recorded Runs of the editor mockup's story, at verdict.png's viewport.
  // focus is the seq of the event the inspector opens on; at stops Replay.
  ["run-review-running.png", "run=review-running&select=review", 960, 724],
  ["run-split-verdict.png", "run=split-verdict&focus=13", 960, 724],
  ["run-looped-back.png", "run=split-verdict&focus=16", 960, 724],
  ["run-replay.png", "run=split-verdict&at=11", 960, 724],
];
if (args.includes("--all"))
  for (const file of readdirSync(join(repo, "examples")))
    if (file.endsWith(".workflow.json")) {
      const name = file.replace(/\.workflow\.json$/, "");
      shots.push([`all-${name}.png`, `view=canvas&file=${name}`, 760, 1100]);
    }

const preview = await startPreview();
preview.preferences(['user_pref("ui.prefersReducedMotion", 1);']);
let failed = false;
for (const [name, query, width, height] of shots) {
  const file = join(output, name);
  // The server answers while Firefox runs, so wait without blocking.
  const result = await new Promise((done) => {
    const child = spawn(firefox, [
      "--headless",
      "--no-remote",
      "--profile",
      preview.profile,
      "--screenshot",
      file,
      `--window-size=${width},${height}`,
      preview.url(query),
    ]);
    let stderr = "";
    child.stderr.on("data", (chunk) => (stderr += chunk));
    const timer = setTimeout(() => child.kill(), 120000);
    child.on("close", (status) => {
      clearTimeout(timer);
      done({ status, stderr });
    });
  });
  if (result.status !== 0 || !existsSync(file)) {
    failed = true;
    console.error(`${name}: Firefox failed\n${result.stderr}`);
  } else console.log(file);
}
preview.close();
process.exit(failed ? 1 : 0);
