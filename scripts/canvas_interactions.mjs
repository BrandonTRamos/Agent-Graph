#!/usr/bin/env node
// Drive the real editor in the service-free preview with headless Firefox
// over its built-in Marionette protocol, and check the edits it saves.
// Run after `npm --prefix desktop ci`:
//
//   node scripts/canvas_interactions.mjs
//
// It covers select, add after a card, drag from the library, connect,
// delete, undo, redo, reviewers, the Loop tag, validate and save. The
// preview stands in for the service, so service validation is not covered.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { readdirSync, readFileSync } from "node:fs";
import { createServer, connect } from "node:net";
import { join } from "node:path";
import { firefox, repo, startPreview } from "./canvas_preview.mjs";

const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

async function freePort() {
  const server = createServer();
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

// Marionette frames each JSON message as `length:json`.
class Marionette {
  constructor(socket) {
    this.socket = socket;
    this.buffer = Buffer.alloc(0);
    this.pending = new Map();
    this.id = 0;
    this.greeting = new Promise((done) => (this.greeted = done));
    socket.on("data", (chunk) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      for (;;) {
        const colon = this.buffer.indexOf(":");
        if (colon < 0) return;
        const length = Number(this.buffer.subarray(0, colon).toString());
        if (this.buffer.length < colon + 1 + length) return;
        const message = JSON.parse(
          this.buffer.subarray(colon + 1, colon + 1 + length).toString(),
        );
        this.buffer = this.buffer.subarray(colon + 1 + length);
        if (!Array.isArray(message)) this.greeted(message);
        else {
          const [, id, error, result] = message;
          const { done, fail } = this.pending.get(id);
          this.pending.delete(id);
          if (error) fail(new Error(error.error + ": " + error.message));
          else done(result);
        }
      }
    });
  }
  send(name, params = {}) {
    const id = ++this.id;
    const body = Buffer.from(JSON.stringify([0, id, name, params]));
    this.socket.write(body.length + ":");
    this.socket.write(body);
    return new Promise((done, fail) => this.pending.set(id, { done, fail }));
  }
}

async function open(port) {
  for (let attempt = 0; attempt < 100; attempt++) {
    try {
      const socket = await new Promise((done, fail) => {
        const s = connect(port, "127.0.0.1", () => done(s));
        s.on("error", fail);
      });
      const client = new Marionette(socket);
      await client.greeting;
      return client;
    } catch {
      await new Promise((done) => setTimeout(done, 200));
    }
  }
  throw new Error("Firefox did not open Marionette");
}

const preview = await startPreview();
const port = await freePort();
preview.preferences([
  `user_pref("marionette.port", ${port});`,
  'user_pref("ui.prefersReducedMotion", 1);',
]);
const browser = spawn(firefox, [
  "--headless",
  "--marionette",
  "--no-remote",
  "--profile",
  preview.profile,
]);
let client;
let outcome;
try {
  client = await open(port);
  await client.send("WebDriver:NewSession", { capabilities: {} });
  await client.send("WebDriver:SetWindowRect", { width: 1120, height: 864 });
  const run = async (script, ...args) =>
    (await client.send("WebDriver:ExecuteScript", { script, args })).value;
  const healthy = async () => {
    assert.equal(
      await run("return window.__journeyErrors"),
      0,
      "Uncaught preview error",
    );
    assert.ok(
      await run("return document.querySelectorAll('.cv-card').length"),
      "No canvas",
    );
  };
  let loaded = false;
  const navigate = async (query) => {
    if (loaded) await healthy();
    await client.send("WebDriver:Navigate", { url: preview.url(query) });
    await healthy();
    loaded = true;
  };
  const find = async (css) =>
    (
      await client.send("WebDriver:FindElement", {
        using: "css selector",
        value: css,
      })
    ).value;
  // A real pointer click, so canvas pointer handlers run.
  async function click(css) {
    const element = await find(css);
    await client.send("WebDriver:PerformActions", {
      actions: [
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            {
              type: "pointerMove",
              origin: { [ELEMENT]: element[ELEMENT] },
              x: 0,
              y: 0,
            },
            { type: "pointerDown", button: 0 },
            { type: "pointerUp", button: 0 },
          ],
        },
      ],
    });
    await client.send("WebDriver:ReleaseActions");
  }
  const label = (name) => `[aria-label="${name}"]`;
  const button = (text) =>
    run(
      `const b = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === arguments[0]);
       if (!b) throw new Error("No button " + arguments[0]); b.click();`,
      text,
    );
  // The draft as the JSON view shows it.
  async function draft() {
    await button("JSON");
    const text = await run(
      `return document.querySelector("pre.ed-source").textContent`,
    );
    await button("Canvas");
    return JSON.parse(text);
  }
  const steps = (definition) => {
    const all = [];
    const walk = (list) =>
      list.forEach((s) => (all.push(s), walk(s.loop?.steps ?? [])));
    walk(definition.steps);
    return Object.fromEntries(all.map((s) => [s.id, s]));
  };
  const inspector = () =>
    run(`return document.querySelector(".ed-inspector").textContent`);

  const original = JSON.parse(
    readFileSync(
      join(repo, "docs/design/workflow-editor.workflow.json"),
      "utf8",
    ),
  );
  await navigate("file=workflow-editor");

  console.log("Journey preview");

  // Ports sit on the middle of a card's top and bottom edges, where the
  // lines end, even with the editor's button padding.
  const offsets = await run(`
    return [...document.querySelectorAll(".cv-port.in, .cv-port.out")].flatMap((port) => {
      const card = port.closest(".cv-card").getBoundingClientRect();
      const box = port.getBoundingClientRect();
      const style = getComputedStyle(port);
      const x = box.x + box.width / 2 - (card.x + card.width / 2);
      const y = box.y + box.height / 2 - (port.classList.contains("in") ? card.y : card.bottom);
      const off = Math.abs(x) > 1 || Math.abs(y) > 1 || style.padding !== "0px" || style.display !== "grid";
      return off ? [port.getAttribute("aria-label") + " " + x + "," + y + " " + style.padding + " " + style.display] : [];
    });`);
  assert.deepEqual(offsets, []);

  // Select cards, a reviewer and the Loop tag.
  await click(label("Step tests"));
  assert.match(await inspector(), /Command Step/);
  await click(label("Reviewer review:reviewer:1"));
  assert.match(
    await inspector(),
    /Reviewer.*Provider.*Model.*Effort.*Focus.*Execution profile/s,
  );
  await click(label("Loop fix"));
  assert.match(await inspector(), /Loop Step.*Maximum Iterations.*At limit/s);
  await click(label("Step review"));
  assert.match(await inspector(), /Decision rule/);

  // Add after a card inside the Loop: it takes over the default route.
  await click(label("Step tests"));
  await button("Wait");
  let state = steps(await draft());
  const added = Object.keys(state).find((id) => !(id in steps(original)));
  assert.deepEqual(state.tests.next, [{ to: added }]);
  assert.deepEqual(state[added].next, [{ to: "review" }]);
  assert.ok(
    state.fix.loop.steps.some((s) => s.id === added),
    "inside the Loop",
  );
  assert.equal(state[added].position, undefined, "no saved position");

  // Undo and redo.
  await click(label("Undo"));
  assert.deepEqual(await draft(), original);
  await click(label("Redo"));
  assert.ok(added in steps(await draft()));

  // Delete keeps the path whole.
  await click(label("Step " + added));
  await click(label("Remove Step"));
  assert.deepEqual(await draft(), original);

  // A connection starts only from a Step without a default route:
  // implement already continues to tests.
  assert.equal(
    await run(
      `return document.querySelector(arguments[0]).disabled`,
      label("Connect from implement"),
    ),
    true,
  );

  // Clicking a route selects its Step's routes; it never pans or clears.
  await click('[data-edge="implement>tests"] .cv-hit');
  assert.match(await inspector(), /Agent Step.*Routes/s);
  assert.equal(
    await run(
      `return document.querySelector('[data-card="implement"]').getAttribute("aria-current")`,
    ),
    "true",
  );

  // Drag a Step from the library onto a card.
  const dropped = await run(`
    const source = [...document.querySelectorAll(".ed-library button")].find((b) => b.textContent.trim() === "Data");
    const target = document.querySelector('[data-card="implement"]').getBoundingClientRect();
    const data = new DataTransfer();
    const at = { clientX: target.x + target.width / 2, clientY: target.y + target.height / 2, bubbles: true, cancelable: true, dataTransfer: data };
    source.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: data }));
    const stage = document.querySelector(".cv-stage");
    stage.dispatchEvent(new DragEvent("dragover", at));
    stage.dispatchEvent(new DragEvent("drop", at));
    return true;`);
  assert.ok(dropped);
  state = steps(await draft());
  const data = Object.keys(state).find((id) => !(id in steps(original)));
  assert.deepEqual(state.implement.next, [{ to: data }]);
  assert.deepEqual(state[data].next, [{ to: "tests" }]);
  await click(label("Undo"));

  // The decision rule sets how many reviewers run. An adjudicated rule
  // adds a third with its own ID; it is edited in the reviewer inspector.
  const strategy = (value) =>
    run(
      `const select = document.querySelector('select[name="strategy"]');
       const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set;
       set.call(select, arguments[0]);
       select.dispatchEvent(new Event("change", { bubbles: true }));`,
      value,
    );
  const reviewerCards = () =>
    run(`return document.querySelectorAll('[data-role="reviewer"]').length`);
  await click(label("Step review"));
  await strategy("adjudicated");
  assert.equal(await reviewerCards(), 3);
  await click(label("Reviewer review:reviewer:2"));
  // The rule needs every reviewer, so none can be removed.
  assert.equal(
    await run(
      `return !!document.querySelector('[aria-label="Remove reviewer"]')`,
    ),
    false,
  );
  assert.match(await inspector(), /needs 3 reviewers; the third adjudicates/);
  await run(`
    const input = document.querySelector('input[name="reviewerModel"]');
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    set.call(input, "claude-opus-5-5");
    input.dispatchEvent(new Event("input", { bubbles: true }));`);
  const review = (await draft()).steps[0].loop.steps[2].review;
  assert.equal(review.reviewers[2].model, "claude-opus-5-5");
  assert.equal(new Set(review.reviewers.map((r) => r.id)).size, 3);
  // Undo removes the third reviewer while it is selected: the inspector
  // falls back to the Review's decision card.
  await click(label("Undo"));
  await click(label("Undo"));
  assert.equal(await reviewerCards(), 2);
  assert.match(await inspector(), /Decision rule/);
  assert.equal(
    await run(
      `return document.querySelector('[data-card="review"]').getAttribute("aria-current")`,
    ),
    "true",
  );
  assert.deepEqual(await draft(), original);

  // Validate, then save an edit. Every field the edit did not touch is kept.
  await click(label("Step open"));
  await run(`
    const input = document.querySelector('input[name="stepName"]');
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    set.call(input, "Open PR");
    input.dispatchEvent(new Event("input", { bubbles: true }));`);
  await button("Validate");
  assert.match(
    await run(`return document.querySelector(".ed-foot").textContent`),
    /Graph valid/,
  );
  await button("Save");
  const saved = await run(`return window.__previewSaved().definition`);
  const expected = structuredClone(original);
  expected.steps[0].loop.steps[3].name = "Open PR";
  assert.deepEqual(saved, expected);

  console.log("Journey edit");

  // Connect draws a default route to a legal target only.
  await navigate("file=connect");
  await click(label("Connect from Choose"));
  const targets = await run(
    `return [...document.querySelectorAll('[data-link="to"]')].map((c) => c.dataset.card)`,
  );
  assert.deepEqual(
    targets,
    ["End"],
    "Fix is already a route, Choose is the source",
  );
  // An illegal drop explains itself and changes nothing.
  await click(label("Connect to Fix"));
  assert.match(
    await run(`return document.querySelector(".ed-foot").textContent`),
    /Choose already goes to Fix/,
  );
  await click(label("Connect from Choose"));
  await click(label("Connect to End"));
  assert.deepEqual(steps(await draft()).Choose.next, [
    { to: "Fix", when: { ref: "inputs.ok", equals: true } },
    { to: "End" },
  ]);

  console.log("Journey connect");

  // A nested Loop's fallback is chosen from the Steps beside it.
  await navigate("file=nested-loops");
  await click(label("Loop Inner"));
  assert.deepEqual(
    await run(`const s = document.querySelector('select[name="loopFallback"]');
      return [s.value, [...s.options].map((o) => o.value)]`),
    ["Rescue", ["", "Rescue", "End"]],
  );

  // A path card of a Parallel shows its own Step and adds into its path.
  await navigate("file=parallel");
  await click(label("Step delivery:item:merge"));
  assert.match(await inspector(), /Wait Step.*Deliver tickets · each item/s);
  assert.equal(
    await run(`return document.querySelector('input[name="stepName"]').value`),
    "Merge ticket",
  );
  assert.doesNotMatch(await inspector(), /Routes|Description/);
  const disabled = await run(
    `return [...document.querySelectorAll(".ed-library button:disabled")].map((b) => b.textContent.trim())`,
  );
  assert.deepEqual(disabled, [
    "Command",
    "GitHub",
    "Review",
    "Loop",
    "TypeScript",
  ]);
  await button("Wait");
  const lane = async () =>
    (await draft()).steps[0].parallel.steps.map((s) => s.name);
  assert.deepEqual(await lane(), [
    "Implement ticket",
    "Merge ticket",
    "Wait",
    "Verify deployment",
  ]);
  assert.match(await inspector(), /Wait Step.*each item/s);
  // A Step another reads stays.
  await click(label("Step delivery:item:implement"));
  await click(label("Remove Step"));
  assert.match(
    await run(`return document.querySelector(".ed-foot").textContent`),
    /Verify deployment reads Implement ticket/,
  );

  // Every name, subtitle, label and tag fits its box as this browser draws
  // it. A card past the width cap is marked clipped and shows its full text
  // on focus.
  const drawn = [
    "workflow-editor",
    "implement-feature",
    ...readdirSync(join(repo, "examples")).map((f) =>
      f.replace(/\.workflow\.json$/, ""),
    ),
    "long-name",
  ];
  for (const file of drawn) {
    await navigate("view=canvas&file=" + file);
    const overflow = await run(`
      const boxes = [
        ...document.querySelectorAll(".cv-card:not([data-clipped]) .cv-copy > *"),
        ...document.querySelectorAll(".cv-label, .cv-tag"),
      ];
      return boxes
        .filter((b) => b.scrollWidth > b.clientWidth || b.scrollHeight > b.clientHeight)
        .map((b) => b.textContent + " " + b.scrollWidth + "x" + b.scrollHeight + ">" + b.clientWidth + "x" + b.clientHeight);`);
    assert.deepEqual(overflow, [], file + " overflows");
  }

  // Every page reads at 13px or more with AA contrast, and its inputs and
  // buttons stand out, in both themes. The Run views also hold still, since
  // this browser asks for reduced motion.
  const legibility = readFileSync(join(repo, "scripts/legibility.js"), "utf8");
  for (const page of [
    "file=workflow-editor&select=implement",
    "file=workflow-editor&select=tests",
    "file=workflow-editor&select=review:reviewer:0",
    "file=workflow-editor&select=fix",
    "file=workflow-editor&select=open",
    "file=parallel&select=delivery",
    "run=review-running&select=review",
    "run=split-verdict&focus=15",
    "run=split-verdict&at=13",
  ]) {
    await navigate(page);
    for (const theme of ["dark", "light"]) {
      await run(
        `document.documentElement.classList.toggle("light", arguments[0] === "light")`,
        theme,
      );
      assert.deepEqual(await run(legibility), [], `${page} in ${theme}`);
    }
  }
  await navigate("view=canvas&file=long-name");
  const full = await run(`
    const card = document.querySelector(".cv-card[data-clipped]");
    card.querySelector(".cv-body").focus();
    return getComputedStyle(card.querySelector(".cv-full")).display;`);
  assert.equal(full, "block", "a clipped name reads in full on focus");

  // A graph wider than the canvas opens with its start in view at a
  // readable zoom, shows which way the rest lies and moves sideways.
  await navigate("file=five-paths");
  const world = () =>
    run(`const stage = document.querySelector(".cv-stage").getBoundingClientRect();
      const start = document.querySelector('[data-role="start"]').getBoundingClientRect();
      const m = new DOMMatrix(getComputedStyle(document.querySelector(".cv-world")).transform);
      return { x: m.e, zoom: m.a, startIn: start.left >= stage.left && start.right <= stage.right,
        more: [...document.querySelectorAll(".cv-more")].map((b) => b.getAttribute("aria-label")) };`);
  const opened = await world();
  assert.ok(opened.zoom >= 0.75 && opened.startIn, JSON.stringify(opened));
  assert.ok(opened.more.length > 0, "an edge button shows the hidden side");
  await click(label(opened.more.at(-1)));
  assert.notEqual((await world()).x, opened.x);
  const before = (await world()).x;
  await run(`document.querySelector(".cv-stage").dispatchEvent(
    new WheelEvent("wheel", { deltaY: 120, shiftKey: true, bubbles: true, cancelable: true }))`);
  const moved = (await world()).x - before;
  assert.ok(Math.abs(moved + 120) < 0.5, "Shift+wheel pans sideways: " + moved);

  // A narrow window keeps the header on one line and opens the library
  // from "+ Add step" on the canvas.
  await client.send("WebDriver:SetWindowRect", { width: 640, height: 700 });
  await navigate("file=workflow-editor");
  const narrow = () =>
    run(`const head = document.querySelector(".ed-head");
      const library = document.querySelector(".ed-library");
      return {
        rows: Math.max(...[...head.children].map((c) => c.getBoundingClientRect().top)) < head.getBoundingClientRect().top + 20 ? 1 : 2,
        library: getComputedStyle(library).display,
        inside: library.getBoundingClientRect().right <= document.querySelector(".ed-canvas").getBoundingClientRect().right,
      };`);
  assert.deepEqual(await narrow(), { rows: 1, library: "none", inside: true });
  await click(label("Step tests"));
  await button("Add step");
  assert.equal((await narrow()).library, "block");
  await button("Wait");
  assert.equal((await narrow()).library, "none", "adding closes the library");
  assert.equal(steps(await draft()).tests.next.length, 1);
  assert.notDeepEqual(steps(await draft()).tests.next, [{ to: "review" }]);
  await healthy();
  console.log("Journey narrow");
  outcome = "Canvas interactions passed";
} catch (error) {
  if (!(error instanceof assert.AssertionError)) throw error;
  console.error(error);
  outcome = "Journey assertion failed";
  process.exitCode = 1;
} finally {
  try {
    await client?.send("WebDriver:DeleteSession");
  } finally {
    client?.socket.destroy();
    if (browser.exitCode === null && browser.signalCode === null) {
      const stopped = once(browser, "close");
      browser.kill();
      await stopped;
    }
    preview.close();
  }
}
console.log(outcome);
