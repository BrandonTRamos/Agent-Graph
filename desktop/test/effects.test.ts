import { mockIPC } from "@tauri-apps/api/mocks";
import { once } from "node:events";
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { act, createElement as h, createRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { createServer } from "vite";
import { readFileSync } from "node:fs";
import { Recorder, reviewers, reviewRunning, splitVerdict } from "./runs.ts";

// Load the real TSX with the same JSX transform and CSS imports as the desktop.
const vite = await createServer({
  root: fileURLToPath(new URL("../", import.meta.url)),
  // Vite resolves its default localhost even in middleware mode. The
  // offline Developer sandbox has no name service.
  server: { host: "127.0.0.1", middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});
after(() => vite.close());

function mount(t) {
  const dom = new JSDOM("<main></main>", { url: "http://localhost/" });
  const { window } = dom;
  const { document, localStorage } = window;
  // jsdom has no media queries. The system starts out dark.
  const system = Object.assign(new window.EventTarget(), { matches: false });
  window.matchMedia = () => system;
  Object.assign(globalThis, {
    window,
    document,
    localStorage,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
  const root = createRoot(document.querySelector("main"));
  t.after(async () => {
    await act(() => root.unmount());
    window.close();
  });
  return async (component, props) => {
    await act(() => root.render(h(component, props)));
  };
}

// What a screen reader says for a control named by its content.
function spoken(node) {
  if (node.nodeType === 3) return node.data;
  if (node.getAttribute("aria-hidden") === "true") return "";
  return (
    node.getAttribute("aria-label") ??
    Array.from(node.childNodes, spoken).join("")
  );
}
const name = (node) => spoken(node).replace(/\s+/g, " ").trim();
const names = (selector) =>
  Array.from(document.querySelectorAll(selector), name);

const story = () => ({
  definition: JSON.parse(
    readFileSync(
      new URL(
        "../../docs/design/workflow-editor.workflow.json",
        import.meta.url,
      ),
    ),
  ),
});

async function openRun(t) {
  const render = mount(t);
  Object.defineProperties(window.HTMLElement.prototype, {
    clientWidth: { value: 800 },
    clientHeight: { value: 600 },
  });
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  const { default: Inspector } = await vite.ssrLoadModule("/src/Inspector.tsx");
  return ({ run, events }) =>
    render(Inspector, { run, events, onSelection() {} });
}

test("opening Runs adds each tab once and leaves closed tabs closed", async (t) => {
  const render = mount(t);
  const { Tools, useLayout } = await vite.ssrLoadModule("/src/Layout.tsx");
  function Workspace({ active }) {
    return h(Tools, {
      ...useLayout(active),
      active,
      runs: [{ id: 1 }, { id: 2 }],
    });
  }
  await render(Workspace, { active: 1 });
  await render(Workspace, { active: 2 });
  await render(Workspace, { active: 1 });
  assert.deepEqual(names(".run-tabs [aria-current]"), [
    "Run tab #1",
    "Run tab #2",
  ]);
  const tabs = () => JSON.parse(localStorage.workspace).tabs;
  assert.deepEqual(tabs(), [1, 2]);
  await act(() => document.querySelector('[aria-label="Close tab 2"]').click());
  await render(Workspace, { active: 1 });
  assert.deepEqual(tabs(), [1]);
});

async function openTheme(t, saved) {
  const render = mount(t);
  if (saved) localStorage.workspace = JSON.stringify(saved);
  const { Tools, useLayout } = await vite.ssrLoadModule("/src/Layout.tsx");
  await render(
    () => h(Tools, { ...useLayout(), runs: [], open() {}, back() {} }),
    {},
  );
  const control = document.querySelector("select");
  return {
    control,
    light: () => document.documentElement.classList.contains("light"),
    choose: (theme) =>
      act(() => {
        control.value = theme;
        control.dispatchEvent(new window.Event("change", { bubbles: true }));
      }),
    system: (light) =>
      act(() => {
        const query = window.matchMedia("(prefers-color-scheme: light)");
        query.matches = light;
        query.dispatchEvent(new window.Event("change"));
      }),
  };
}

test("a new installation follows the system theme as it changes", async (t) => {
  const theme = await openTheme(t);
  assert.equal(name(theme.control), "Theme");
  assert.deepEqual(
    Array.from(theme.control.options, (option) => option.text),
    ["System", "Light", "Dark"],
  );
  assert.equal(theme.control.value, "System");
  assert.equal(theme.light(), false);
  await theme.system(true);
  assert.equal(theme.light(), true);
  await theme.system(false);
  assert.equal(theme.light(), false);
});

test("a chosen theme ignores the system and survives a restart", async (t) => {
  const theme = await openTheme(t);
  await theme.choose("Light");
  assert.equal(theme.light(), true);
  await theme.choose("Dark");
  await theme.system(true);
  assert.equal(theme.light(), false);

  const restarted = await openTheme(t, JSON.parse(localStorage.workspace));
  assert.equal(restarted.control.value, "Dark");
  await restarted.choose("System");
  assert.equal(JSON.parse(localStorage.workspace).theme, "System");
});

test("an existing installation keeps its saved theme", async (t) => {
  for (const [light, name] of [
    [true, "Light"],
    [false, "Dark"],
  ]) {
    const theme = await openTheme(t, { light, width: 240 });
    assert.equal(theme.control.value, name);
    await theme.system(!light);
    assert.equal(theme.light(), light);
    assert.equal(JSON.parse(localStorage.workspace).width, 240);
  }
});

test("a Watch frame keeps cleanup confirmation until Workspace state changes", async (t) => {
  const render = mount(t);
  const { WorkspacePanel } = await vite.ssrLoadModule("/src/Projects.tsx");
  const workspace = {
    base: "abc",
    mode: "isolated",
    cleaned: false,
    recovered: false,
  };
  const frame = (changes = {}) =>
    render(WorkspacePanel, {
      connected: true,
      run: {
        id: 1,
        finishedAt: 20,
        status: "succeeded",
        workspace: { ...workspace, ...changes },
      },
    });
  mockIPC((command, args) => {
    if (command === "act" && args.operation.op === "inspectWorkspace")
      return { head: "abc", blocked: null, cleanupPending: false };
    throw new Error("Unexpected native operation");
  });
  await frame();
  const details = document.querySelector("details");
  await act(async () => {
    const toggled = once(details, "toggle");
    details.open = true;
    await toggled;
  });
  const cleanup = Array.from(document.querySelectorAll("button")).find(
    (button) => button.textContent === "Clean up",
  );
  await act(() => cleanup.click());
  await frame();
  assert.match(details.textContent, /Confirm cleanup/);
  await frame({ cleaned: true });
  assert.match(details.textContent, /Workspace cleaned/);
  assert.doesNotMatch(details.textContent, /Confirm cleanup/);
});

test("new Workspace state never shows actions from the previous inspection", async (t) => {
  const render = mount(t);
  const { WorkspacePanel } = await vite.ssrLoadModule("/src/Projects.tsx");
  mockIPC(() => ({ head: "abc", blocked: null }));
  let recover;
  function Panel() {
    const [recovered, setRecovered] = useState(false);
    recover = () => setRecovered(true);
    return h(WorkspacePanel, {
      connected: true,
      run: {
        id: 1,
        finishedAt: 20,
        status: "cancelled",
        workspace: { base: "abc", mode: "isolated", recovered },
      },
    });
  }
  await render(Panel, {});
  const details = document.querySelector("details");
  await act(async () => {
    const toggled = once(details, "toggle");
    details.open = true;
    await toggled;
  });
  assert.match(details.textContent, /Clean up/);
  // Watch updates arrive outside act, so the browser can paint between a
  // commit and its passive effects. Read the first frame it could paint.
  globalThis.IS_REACT_ACT_ENVIRONMENT = false;
  const painted = await new Promise((resolve) => {
    new window.MutationObserver(() => resolve(details.textContent)).observe(
      details,
      { childList: true, subtree: true, characterData: true },
    );
    recover();
  });
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  assert.match(painted, /Recovered/);
  assert.doesNotMatch(painted, /Clean up/);
  await act(() => {});
});

test("saved workflows arrive without moving the other source controls", async (t) => {
  const render = mount(t);
  window.HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  const { WorkflowForm } = await vite.ssrLoadModule("/src/WorkflowForm.tsx");
  let reply;
  mockIPC(() => new Promise((resolve) => (reply = resolve)));
  const ref = createRef();
  await render(WorkflowForm, { ref, events: [], disabled: false });
  await act(() => ref.current.createNew());
  const labels = () => document.querySelectorAll("dialog label").length;
  const [picker] = document.querySelectorAll("dialog select");
  const before = labels();
  assert.equal(picker.disabled, true);
  assert.equal(picker.value, "");
  await act(() =>
    reply({ projects: [{ path: "/example", workflows: ["a.json"] }] }),
  );
  assert.equal(labels(), before);
  assert.equal(document.querySelector("dialog select"), picker);
  assert.equal(picker.disabled, false);
  assert.equal(picker.options[1].text, "example · a.json");
});

test("native alerts group new events, skip history and stay silent across Replay", async (t) => {
  const render = mount(t);
  const { Notifications } = await vite.ssrLoadModule("/src/Notifications.tsx");
  localStorage.notifications = JSON.stringify({
    '["Local","Workflow"]': { native: true, group: true, muted: [] },
  });
  const sent = [];
  mockIPC((command, payload) => {
    sent.push([command, payload]);
    return false;
  });
  const runs = [{ id: 1, steps: [{ id: "build", attempts: [] }] }];
  const frame = (count, replaying = false) =>
    render(Notifications, {
      runs,
      replaying,
      events: Array.from({ length: count }, (_, seq) => ({
        seq,
        runId: 1,
        stepId: "build",
        attempt: 1,
        kind: "failed",
      })),
    });
  await frame(1);
  assert.deepEqual(sent, []);
  await frame(3);
  const notification = ["notify", { run: 1, category: "Failures" }];
  assert.deepEqual(sent, [notification]);
  await frame(4, true);
  await frame(4);
  assert.deepEqual(sent, [notification]);
  await frame(5);
  assert.deepEqual(sent, [notification, notification]);
});

test("Inspector keeps a panned viewport and only reports new selections to the latest listener", async (t) => {
  const render = mount(t);
  Object.defineProperties(window.HTMLElement.prototype, {
    clientWidth: { value: 800 },
    clientHeight: { value: 600 },
  });
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  const { default: Inspector } = await vite.ssrLoadModule("/src/Inspector.tsx");
  const selections = [];
  const frame = (label) =>
    render(Inspector, {
      run: {
        id: 1,
        status: "running",
        steps: ["build", "test"].map((id) => ({
          id,
          host: "local",
          attempts: [],
        })),
      },
      events: [],
      onSelection: (id) => {
        selections.push([label, id]);
      },
    });
  await frame("initial");
  assert.deepEqual(selections, [["initial", "build"]]);
  const stage = document.querySelector(".cv-stage");
  const before = stage.style.backgroundPosition;
  await act(() => {
    stage.dispatchEvent(new window.WheelEvent("wheel", { deltaX: 35 }));
  });
  const panned = stage.style.backgroundPosition;
  assert.notEqual(panned, before);
  await frame("update");
  assert.equal(stage.style.backgroundPosition, panned);
  await act(() => {
    window.dispatchEvent(
      new window.KeyboardEvent("keydown", { altKey: true, key: "ArrowDown" }),
    );
  });
  assert.deepEqual(selections, [
    ["initial", "build"],
    ["update", "test"],
  ]);
});

test("the shared client wraps a desktop operation in the act command", async (t) => {
  mount(t);
  const { invokeOperation } = await vite.ssrLoadModule("/src/service.ts");
  const calls = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    return { workflows: [] };
  });
  const result = await invokeOperation({ op: "listWorkflows" });
  assert.deepEqual(calls, [["act", { operation: { op: "listWorkflows" } }]]);
  assert.deepEqual(result, { workflows: [] });
});

test("Run controls request changes and wait for Watch to update Run state", async (t) => {
  const render = mount(t);
  const { useService } = await vite.ssrLoadModule("/src/service.ts");
  const calls = [];
  let watch;
  mockIPC((command, args) => {
    if (command === "watch") {
      watch = args.updates;
      return;
    }
    calls.push([command, args]);
    return { run: { id: 7, status: "paused" } };
  });
  let client;
  function Client() {
    client = useService();
    return null;
  }
  await render(Client);
  assert.ok(client.disabled);
  const frame = (cursor, status) =>
    act(() =>
      watch.onmessage({
        cursor,
        events: [],
        runs: [{ id: 7, status, steps: [] }],
      }),
    );
  await frame(1, "running");
  assert.ok(!client.disabled);
  for (const op of ["pause", "resume", "cancel", "retry"]) {
    await act(async () => {
      assert.equal(await client.act({ op, id: 7 }), 7);
    });
    assert.deepEqual(calls.pop(), ["act", { operation: { op, id: 7 } }]);
    assert.equal(client.runs[0].status, "running");
  }
  await frame(2, "paused");
  assert.equal(client.runs[0].status, "paused");
});

test("Inspector opens only canonical, visible Actions runs through the native shell", async (t) => {
  const render = mount(t);
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  const { default: Inspector } = await vite.ssrLoadModule("/src/Inspector.tsx");
  const calls = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
  });
  const url = "https://github.com/owner/repo/actions/runs/123";
  await render(Inspector, {
    run: {
      id: 1,
      status: "running",
      steps: [{ id: "build", host: "local", attempts: [] }],
    },
    events: [{ url }, { url, sensitive: true }, { url: url + "/logs" }].map(
      (github, seq) => ({
        seq,
        github,
        at: 1,
        runId: 1,
        stepId: "build",
        attempt: 1,
        kind: "completed",
      }),
    ),
    onSelection() {},
  });
  const links = Array.from(document.querySelectorAll("button")).filter(
    (button) => button.textContent === "Open Actions run",
  );
  assert.equal(links.length, 1);
  await act(() => links[0].click());
  assert.deepEqual(calls, [
    ["open_actions_run", { owner: "owner", repository: "repo", id: "123" }],
  ]);
  assert.match(document.body.textContent, /Opened Actions run/);
});

test("a pinned Attempt survives Watch updates and yields when restricted", async (t) => {
  const render = mount(t);
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  const { default: Inspector } = await vite.ssrLoadModule("/src/Inspector.tsx");
  const frame = (count, hidden = false) =>
    render(Inspector, {
      run: {
        id: 1,
        status: "running",
        steps: [
          {
            id: "build",
            host: "local",
            attempts: Array.from({ length: count }, (_, i) => ({
              number: i + 1,
              startedAt: i + 1,
              finishedAt: i + 2,
              output: "result-" + (i + 1),
              status: "failed",
              sensitive: hidden && !i,
            })),
          },
        ],
      },
      events: [],
      onSelection() {},
    });
  await frame(2);
  const selected = () =>
    document.querySelector('button[aria-pressed="true"].btn')?.textContent;
  assert.equal(selected(), "Attempt 2");
  await act(() =>
    Array.from(document.querySelectorAll("button"))
      .find((b) => b.textContent === "Attempt 1")
      .click(),
  );
  await frame(3);
  assert.equal(selected(), "Attempt 1");
  assert.match(document.body.textContent, /result-1/);
  await frame(3, true);
  assert.equal(selected(), "Attempt 3");
  assert.doesNotMatch(document.body.textContent, /result-1|Attempt 1/);
});

test("Watch rejects stale frames and restricted decisions after a failed request", async (t) => {
  const render = mount(t);
  const { useService } = await vite.ssrLoadModule("/src/service.ts");
  let client, watch;
  mockIPC((command, args) => {
    if (command === "watch") {
      watch = args.updates;
      return;
    }
    if (args.operation.op === "pause") throw new Error("Denied");
    return { run: { id: 7 } };
  });
  function Client() {
    client = useService();
    return null;
  }
  await render(Client);
  const run = {
    id: 7,
    steps: [{ id: "show" }, { id: "hide", sensitive: true }],
    authorization: { pending: { stepId: "hide" } },
    decisions: [{ stepId: "show" }, { stepId: "removed" }, { stepId: "hide" }],
  };
  await act(() =>
    watch.onmessage({
      cursor: 3,
      events: [{ seq: 3 }],
      runs: [run, { id: 8, visibility: "restricted" }],
    }),
  );
  await act(async () => {
    assert.equal(await client.act({ op: "pause", id: 7 }), undefined);
  });
  assert.match(client.error, /Denied/);
  assert.equal(client.disabled, false);
  await act(() => watch.onmessage({ cursor: 2, events: [], runs: [] }));
  assert.equal(client.cursor, 3);
  assert.deepEqual(client.runs, [
    {
      id: 7,
      steps: [{ id: "show" }],
      decisions: [{ stepId: "show" }],
      authorization: undefined,
    },
  ]);
  await act(async () => {
    assert.equal(await client.act({ op: "cancel", id: 7 }), 7);
  });
  assert.equal(client.error, "");
  await act(() =>
    watch.onmessage({ cursor: 4, events: [{ seq: 3 }, { seq: 4 }], runs: [] }),
  );
  assert.deepEqual(client.events, [{ seq: 3 }, { seq: 4 }]);
  assert.deepEqual(client.runs, []);
});

// What a person sees and hears of a Run that Watch sent, in every view.
async function everyView(t, { run, events }) {
  const render = mount(t);
  Object.defineProperties(window.HTMLElement.prototype, {
    clientWidth: { value: 800 },
    clientHeight: { value: 600 },
  });
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  window.HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  const load = (file) => vite.ssrLoadModule("/src/" + file);
  const { useService } = await load("service.ts");
  const { visibleActivity } = await load("evidence.ts");
  const { atEvent } = await load("replayState.ts");
  const { Announcer } = await load("Announcer.tsx");
  const { Approval } = await load("Approval.tsx");
  const { Dashboard } = await load("Dashboard.tsx");
  const { default: Inspector } = await load("Inspector.tsx");
  const { LoopPause } = await load("Iterations.tsx");
  const { Notifications } = await load("Notifications.tsx");
  let watch;
  mockIPC((command, args) => {
    if (command === "watch") watch = args.updates;
  });
  function Client() {
    const { runs, events } = useService();
    const [live] = runs;
    if (!live) return null;
    const shown = visibleActivity(live, events);
    const replayed = atEvent(live, shown);
    const inspect = (run) =>
      h(Inspector, { run, events: shown, onSelection() {} });
    return h("div", null, [
      h(Announcer, { key: 1, run: live, replaying: false }),
      h(Dashboard, {
        key: 2,
        view: "Dashboard",
        runs,
        events,
        labels: new Map(),
        open() {},
      }),
      h(Notifications, { key: 3, runs, events, active: live, open() {} }),
      live.authorization?.pending && h(Approval, { key: 4, run: live }),
      live.loopPause && h(LoopPause, { key: 5, run: live }),
      h("section", { key: 6, className: "live" }, inspect(live)),
      h("section", { key: 7, className: "replay" }, inspect(replayed)),
    ]);
  }
  await render(Client);
  const send = (cursor, run, events) =>
    act(() => watch.onmessage({ cursor, runs: [run], events }));
  // The Announcer tells only what changes while the Run is open.
  await send(1, { ...run, status: "running", authorization: undefined }, []);
  await send(1000, run, events);
  await act(() => document.querySelector('[title="Notifications"]').click());
  return document.body.outerHTML.replace(/<svg.*?<\/svg>/g, "");
}
const recorded = (name) =>
  JSON.parse(
    readFileSync(new URL(`fixtures/runs/${name}.json`, import.meta.url)),
  );
const hide = { visibility: "restricted" };

test("a Step withheld by one pass is withheld in every view", async (t) => {
  const { run, events } = recorded("gate");
  // Only the first pass marks it. The second asks for its approval.
  Object.assign(run.steps[0].iterations[0].steps[0], hide);
  const shown = await everyView(t, { run, events });
  assert.doesNotMatch(shown, /check(?! the current Step)/i);
  assert.match(
    document.querySelector(".live .cv-card:last-child").textContent,
    /Repeat/,
  );
});

test("a withheld Loop does not tell that it reached its limit", async (t) => {
  const { run, events } = recorded("pause");
  Object.assign(run.steps[0], hide);
  const shown = await everyView(t, { run, events });
  assert.doesNotMatch(shown, /spin|tick|limit/i);
  assert.match(shown, /Done/);
});

test("a withheld Parallel Branch is neither named nor counted", async (t) => {
  const { run, events } = recorded("parallel");
  Object.assign(run.steps[0].parallel.branches[0], hide);
  const shown = await everyView(t, { run, events });
  assert.doesNotMatch(shown, /\bbase\b|\bverify\b|of 4|of 5/i);
  assert.match(shown, /queued/i);
  for (const view of [".live", ".replay"])
    assert.match(
      document.querySelector(view + " .run-activity").textContent,
      /^Batch is running 2 branches\./,
    );
});

test("a withheld Step of a collection is withheld for every item", async (t) => {
  const { run, events } = recorded("collection");
  const [first] = run.steps[0].parallel.branches;
  Object.assign(
    first.steps.find((s) => s.id === "merge"),
    hide,
  );
  const shown = await everyView(t, { run, events });
  assert.doesNotMatch(shown, /\bmerge\b|of 3 steps/i);
  assert.match(shown, /\bimplement\b/i);
});

test("a route to a withheld Step does not name it", async (t) => {
  const { run, events } = recorded("bypass");
  Object.assign(
    run.steps.find((s) => s.id === "mid"),
    hide,
  );
  const shown = await everyView(t, { run, events });
  assert.doesNotMatch(shown, /\bmid\b/i);
});

test("notifications withdraw revoked Attempts and mask nested requests before display and native delivery", async (t) => {
  const render = mount(t);
  const { Notifications } = await vite.ssrLoadModule("/src/Notifications.tsx");
  localStorage.notifications = JSON.stringify({
    '["Local","Workflow"]': { native: true, group: false, muted: [] },
  });
  const sent = [];
  mockIPC((command, payload) => {
    sent.push([command, payload]);
    return false;
  });
  const frame = (events, restricted = false) =>
    render(Notifications, {
      runs: [
        {
          id: 1,
          steps: [
            {
              id: "build",
              attempts: [{ number: 1, sensitive: restricted }, { number: 2 }],
            },
          ],
        },
      ],
      events,
      replaying: false,
    });
  await frame([]);
  const question = {
    runId: 1,
    stepId: "build",
    kind: "sessionWaiting",
    at: 42,
  };
  const events = [
    { ...question, seq: 1, attempt: 1, message: "withdraw-on-reconnect" },
    {
      ...question,
      seq: 2,
      attempt: 2,
      visibility: "restricted",
      message: "planted-hidden-event",
    },
    {
      ...question,
      seq: 3,
      attempt: 2,
      data: { sensitive: true, request: "planted-hidden-data" },
      message: "public fallback",
    },
    {
      ...question,
      seq: 4,
      attempt: 2,
      data: { request: "public question GH_TOKEN=planted-private" },
    },
  ];
  await frame(events);
  const alert = ["notify", { run: 1, category: "Questions" }];
  assert.deepEqual(sent, [alert, alert, alert]);
  const toast = document.querySelector('[role="status"]');
  assert.match(toast.textContent, /public question GH_TOKEN=\[Redacted\]/);
  window.HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  await act(() =>
    document.querySelector('button[title="Notifications"]').click(),
  );
  const panel = document.querySelector("dialog");
  assert.match(panel.textContent, /withdraw-on-reconnect/);
  // Names include the count and the state on show.
  assert.deepEqual(names('[title="Notifications"]'), ["Notifications 3"]);
  await act(() => panel.querySelector(".btn").click());
  assert.ok(names(".preferences button").includes("Questions On"));
  await act(() => panel.querySelector(".btn").click());
  assert.doesNotMatch(panel.outerHTML, /planted-/);
  await frame(events, true);
  assert.doesNotMatch(panel.outerHTML, /withdraw-on-reconnect|planted-/);
  assert.match(panel.textContent, /public fallback/);
  assert.match(panel.textContent, /public question/);
  assert.equal(sent.length, 3);
});

test("an empty reason sends nothing and moves focus to the field", async (t) => {
  const render = mount(t);
  const { Approval } = await vite.ssrLoadModule("/src/Approval.tsx");
  const sent = [];
  // React looks for this event API on a focused input when it loads
  // before the document does.
  window.HTMLElement.prototype.attachEvent = () => {};
  window.HTMLElement.prototype.detachEvent = () => {};
  const frame = (kind, disabled = false) =>
    render(Approval, {
      disabled,
      act: (operation) => sent.push(operation),
      run: {
        id: 7,
        title: "Ship export retry fix",
        steps: [],
        authorization: {
          trust: "trusted",
          revision: "a".repeat(64),
          pending: { id: "7-1", kind, stepId: "ship", detail: "", changes: [] },
        },
      },
    });
  const button = (text) =>
    Array.from(document.querySelectorAll("button")).find(
      (b) => b.textContent === text,
    );
  const remember = () => document.querySelector("[type=checkbox]");

  await frame("gate", true);
  assert.ok(button("Approve and continue").disabled);
  assert.ok(button("Reject and stop").disabled);
  await frame("gate");
  assert.equal(remember(), null);
  await act(() => button("Reject and stop").click());
  const field = document.querySelector("[name=decisionReason]");
  assert.deepEqual(sent, []);
  assert.equal(document.activeElement, field);
  assert.equal(field.getAttribute("aria-invalid"), "true");
  const described = () =>
    document.getElementById(field.getAttribute("aria-describedby")).textContent;
  assert.match(described(), /Enter a reason/);

  await frame("fullAccess");
  assert.ok(remember());
  await act(() => button("Allow Full access").click());
  assert.deepEqual(sent, []);
});

test("graph cards and Loop tags are announced with the status they show", async (t) => {
  const show = await openRun(t);
  await show(reviewRunning(story()));
  assert.deepEqual(names(".cv-body"), [
    "Issue selected",
    "Implement fix Claude · Sonnet 4.5 Succeeded",
    "Run tests npm test · 8s Succeeded",
    "Codex review Running",
    "Claude review Running",
    "Evaluate reviews 0 of 2 reviews Waiting",
    "Open pull request Waiting for Evaluate reviews",
  ]);
  assert.deepEqual(names(".cv-tag"), ["Fix · 1/5"]);

  await show(splitVerdict(story()));
  assert.deepEqual(names(".cv-tag"), ["Fix · 2/5"]);
  await act(() => document.querySelector(".cv-tag").click());
  await act(() =>
    Array.from(document.querySelectorAll(".passes button"))[1].click(),
  );
  assert.deepEqual(names(".cv-tag"), ["Fix · 2/5 · Pass 1"]);
  assert.deepEqual(names('[data-card^="review"] .cv-body'), [
    "Codex review Changes requested",
    "Claude review Approved",
    "Evaluate reviews Changes requested",
  ]);
});

test("every stopped status is announced once", async (t) => {
  const show = await openRun(t);
  const run = (status, step) => ({
    run: {
      id: 1,
      status,
      steps: [
        {
          id: "build",
          host: "local",
          attempts: [step],
          next: [{ to: "ship" }],
        },
        { id: "ship", host: "local", attempts: [] },
      ],
    },
    events: [],
  });
  const attempt = (status) => ({
    number: 1,
    status,
    startedAt: 1000,
    finishedAt: 4000,
  });
  const cards = async (status, step) => {
    await show(run(status, attempt(step)));
    return names(".cv-body").slice(1);
  };
  assert.deepEqual(await cards("failed", "failed"), [
    "Build Failed · 3s",
    "Ship Skipped",
  ]);
  assert.deepEqual(await cards("cancelled", "cancelled"), [
    "Build Cancelled",
    "Ship Cancelled",
  ]);
  assert.deepEqual(await cards("paused", "paused"), [
    "Build Paused",
    "Ship Waiting for Build",
  ]);
});

test("dashboard rows are announced with their Run, status and progress", async (t) => {
  const render = mount(t);
  const { Dashboard } = await vite.ssrLoadModule("/src/Dashboard.tsx");
  const { run, events } = reviewRunning(story());
  const now = Date.now();
  run.startedAt = now - 60_000;
  const failed = {
    ...run,
    id: 7,
    title: "Upgrade",
    status: "failed",
    project: "/work/hub",
    finishedAt: now,
  };
  const gate = {
    ...run,
    id: 8,
    status: "paused",
    decisions: [{ stepId: "open", title: "Approve the change" }],
  };
  await render(Dashboard, {
    view: "Dashboard",
    runs: [run, failed, gate],
    events,
    labels: new Map([["/work/hub", "hub"]]),
    open() {},
  });
  const rows = names(".summary");
  assert.match(
    rows[0],
    /^Prevent duplicate exports Waiting for your decision: Approve the change\. Relay · #8 · Issue to PR Paused Review /,
  );
  assert.match(
    rows[1],
    /^Prevent duplicate exports Codex and Claude are reviewing the fix\. Relay · #184 · Issue to PR Running 2 of 6 steps done Started 1 min ago$/,
  );
  assert.match(rows[2], /^Upgrade .+ hub · #7 · Issue to PR Failed just now$/);
  // The full path and the exact time stay on demand.
  assert.ok(document.querySelector('[title="/work/hub"]'));
  assert.match(document.querySelector("time").title, /\d:\d\d:\d\d/);
  // The Run page tells the same sentence and the same progress.
  const show = await openRun(t);
  await show({ run, events });
  assert.match(
    document.querySelector(".run-activity").textContent,
    /^Codex and Claude are reviewing the fix\./,
  );
  assert.match(document.body.textContent, /2 of 6 steps done/);
});

test("each status has its own icon shape", async (t) => {
  const render = mount(t);
  const { Status } = await vite.ssrLoadModule("/src/presentation.tsx");
  const statuses = [
    "running",
    "succeeded",
    "failed",
    "waiting",
    "paused",
    "skipped",
    "cancelled",
  ];
  const shapes = new Set();
  for (const value of statuses) {
    await render(Status, { value });
    shapes.add(document.querySelector(".status svg path").getAttribute("d"));
    assert.equal(names(".status")[0].toLowerCase(), value);
  }
  assert.equal(shapes.size, statuses.length);
});

test("only status changes and new decisions on the open Run are announced", async (t) => {
  const render = mount(t);
  const { Announcer } = await vite.ssrLoadModule("/src/Announcer.tsx");
  const { run } = splitVerdict(story());
  const said = async (changes, replaying = false) => {
    await render(Announcer, { run: { ...run, ...changes }, replaying });
    const regions = document.querySelectorAll("[aria-live=polite]");
    assert.equal(regions.length, 1);
    return regions[0].textContent;
  };
  // Opening a Run is not news, and neither is another Watch frame.
  assert.equal(await said({}), "");
  assert.equal(await said({ steps: [] }), "");
  const pending = (id) => ({
    status: "paused",
    authorization: {
      pending: { id, kind: "start", stepId: "fix", changes: [] },
    },
  });
  assert.equal(await said(pending("a")), "Status: Paused. Start this Run?");
  const first = document.querySelector("[aria-live] > *");
  assert.equal(await said(pending("b")), "Start this Run?");
  // The same words again are a new node, so they are read again.
  assert.notEqual(document.querySelector("[aria-live] > *"), first);
  assert.equal(
    await said({
      status: "paused",
      loopPause: { id: "c", stepId: "fix", limit: 5 },
    }),
    "Loop limit reached",
  );
  // Replay is silent. A change missed meanwhile is told on the way back.
  assert.equal(await said({ status: "running" }, true), "");
  assert.equal(await said({ status: "succeeded" }, true), "");
  assert.equal(await said({ status: "succeeded" }), "Status: Succeeded");
});

test("timeline entries are never announced as they arrive", async (t) => {
  const show = await openRun(t);
  const record = new Recorder(9, "Export", {
    definition: {
      name: "Build",
      steps: [{ id: "build", command: { argv: ["make"] } }],
    },
  });
  record.start("build");
  await show(record);
  record.message(["build"], "Compiling", {
    error: "Lost the cache",
    timedOut: true,
  });
  await show(record);
  assert.match(document.body.textContent, /Lost the cache/);
  assert.equal(
    document.querySelector("[aria-live],[role=alert],[role=status],[role=log]"),
    null,
  );
});

test("a dashboard row follows its Run across Watch frames", async (t) => {
  const render = mount(t);
  const { Dashboard } = await vite.ssrLoadModule("/src/Dashboard.tsx");
  const { run, events } = splitVerdict(story());
  const show = async (changes, shown = events) => {
    await render(Dashboard, {
      view: "Runs",
      labels: new Map(),
      open() {},
      // Every frame sends every Run anew.
      runs: [structuredClone({ ...run, ...changes })],
      events: [...shown],
    });
    return document.querySelector(".activity").textContent;
  };
  assert.equal(await show({}), "Running Implement fix.");
  assert.equal(await show({}), "Running Implement fix.");
  assert.equal(await show({ status: "paused" }), "Paused at Implement fix.");
  // A Step withdrawn on reconnect takes its name with it, with no new event.
  const withdrawn = structuredClone(run.steps);
  withdrawn[0].iterations[1].steps[0].visibility = "restricted";
  assert.equal(await show({ steps: withdrawn }), "Running Fix.");
});

const REVIEW = ["fix", 1, "review"];
const click = (element) => act(() => element.click());
const button = (label) =>
  Array.from(document.querySelectorAll("aside button")).find(
    (b) => name(b) === label,
  );
const reviewTabs = () => names("aside [role=tab]");
const panel = () =>
  document.querySelector("aside [role=tabpanel]:not([hidden])");
const openReviewer = (index) =>
  click(
    document.querySelector(`[data-card="review:reviewer:${index}"] .cv-body`),
  );

test("a Step's ID and Host are in Details, not in its header", async (t) => {
  const show = await openRun(t);
  const record = new Recorder(9, "Export", {
    definition: {
      name: "Build",
      steps: [{ id: "buildAll", name: "Build", command: { argv: ["make"] } }],
    },
  });
  await show(record.start("buildAll"));
  const text = (selector) => document.querySelector(selector).textContent;
  assert.doesNotMatch(text(".identity"), /buildAll|Host/);
  await click(button("Details"));
  assert.match(panel().textContent, /buildAll/);
  assert.match(panel().textContent, /Host/);
});

test("a Run without recorded routes does not guess what a Step waits for", async (t) => {
  const show = await openRun(t);
  const record = new Recorder(9, "Export", {
    definition: { name: "Build", steps: [{ id: "first" }, { id: "second" }] },
  });
  record.start("first");
  record.run.snapshot = undefined;
  await show(record);
  await click(document.querySelector('[data-card="second"] .cv-body'));
  assert.doesNotMatch(
    document.querySelector(".identity").textContent,
    /Waiting for/,
  );
});

test("a reviewer has one row of tabs and a timeline in words", async (t) => {
  const show = await openRun(t);
  const record = reviewRunning(story());
  record.reviewer(REVIEW, 0, "agentTool", { command: "git show e862f10" });
  await show(record);
  await openReviewer(0);
  assert.equal(document.querySelectorAll("aside [role=tablist]").length, 1);
  assert.deepEqual(reviewTabs(), [
    "Activity",
    "Findings",
    "Changes",
    "Details",
  ]);
  const entries = () =>
    Array.from(panel().querySelectorAll("article"), (e) =>
      name(e).replace(/^.*?[AP]M /, ""),
    );
  assert.deepEqual(entries(), [
    "Reviewer startedRaw JSON",
    "Tracing the export keyRaw JSON",
    "Tool requestCommandgit show e862f10Raw JSON",
  ]);
  // The recorded data stays one click away, and only for that event.
  await click(panel().querySelectorAll(".raw-toggle")[1]);
  assert.equal(
    panel().querySelector("article pre").textContent,
    '{\n  "text": "Tracing the export key"\n}',
  );
  assert.doesNotMatch(panel().textContent, /isolated per user/);

  await click(button("Changes"));
  assert.match(panel().textContent, /insertOrGet/);
  await click(button("Details"));
  assert.match(panel().textContent, /export jobs are isolated per user/);
  assert.match(panel().textContent, /Read-only/);
  assert.match(panel().textContent, /linux-01/);

  // Back to the Step, which has its own tabs again.
  await click(button("Both reviews"));
  assert.equal(reviewTabs()[0], "Reviews");
  assert.deepEqual(
    names(".review-card strong"),
    reviewers.map((r) => r.id),
  );
});

test("Findings tell a verdict, a pending one, a failed report and no findings apart", async (t) => {
  const show = await openRun(t);
  const findings = async (record, index) => {
    await show(record);
    await openReviewer(index);
    await click(button("Findings"));
    return name(panel());
  };
  const record = reviewRunning(story());
  assert.equal(await findings(record, 0), "Verdict pending.");

  record.reviewer(REVIEW, 0, "reviewerFinished", {
    report: {
      verdict: "requestChanges",
      rationale: "Scope the key. password=hunter2",
      findings: [
        {
          location: "src/export.ts:42",
          severity: "high",
          evidence: "Missing user ID",
        },
        { visibility: "restricted", evidence: "HIDDEN_FINDING" },
      ],
    },
  });
  const report = await findings(record, 0);
  for (const words of [
    "Changes requested",
    "Scope the key. password=[Redacted]",
    "High · src/export.ts:42",
    "Missing user ID",
    "Restricted",
  ])
    assert.ok(report.includes(words), report);
  assert.doesNotMatch(document.body.innerHTML, /HIDDEN_FINDING|hunter2/);
  await click(panel().querySelector(".raw-toggle"));
  assert.match(panel().textContent, /"location": "src\/export.ts:42"/);
  assert.doesNotMatch(document.body.innerHTML, /HIDDEN_FINDING|hunter2/);

  record.reviewer(REVIEW, 1, "reviewerFinished", { error: "Invalid report" });
  const failed = await findings(record, 1);
  assert.match(failed, /report failed.*Invalid report/);

  record.reviewer(REVIEW, 1, "reviewerFinished", {
    report: {
      verdict: "approve",
      rationale: "A unique constraint",
      findings: [],
    },
  });
  const approved = await findings(record, 1);
  assert.match(approved, /Approved.*unique constraint.*No findings\./);

  const stopped = reviewRunning(story());
  stopped.finish(REVIEW, "failed");
  assert.equal(await findings(stopped, 0), "No verdict recorded.");
});

test("a reviewer's prompt, session and messages keep their restrictions", async (t) => {
  const show = await openRun(t);
  const record = reviewRunning(story());
  const secret = { visibility: "restricted", text: "NEVER_SHOW_THIS" };
  record.reviewer(REVIEW, 0, "agentMessage", secret);
  record.reviewer(REVIEW, 0, "sessionStarted", {
    id: "conversation",
    provider: "codex",
    actions: [],
    apiKey: "NEVER_SHOW_THIS",
  });
  record.reviewer(REVIEW, 0, "agentMessage", { text: "token=NEVER_SHOW_THIS" });
  await show(record);
  await openReviewer(0);
  assert.match(panel().textContent, /token=\[Redacted\]/);
  for (const tab of reviewTabs()) {
    await click(button(tab));
    for (const raw of panel().querySelectorAll(".raw-toggle")) await click(raw);
    assert.doesNotMatch(document.body.innerHTML, /NEVER_SHOW_THIS/);
  }
  assert.match(panel().textContent, /conversation/);
});

test("a reviewer without a round yet says so", async (t) => {
  const show = await openRun(t);
  const record = new Recorder(3, "Export", story());
  record.start("fix", 1, "implement");
  await show(record);
  await openReviewer(0);
  assert.deepEqual(reviewTabs(), [
    "Activity",
    "Findings",
    "Changes",
    "Details",
  ]);
  assert.match(panel().textContent, /Waiting to start/);
  await click(button("Findings"));
  assert.equal(name(panel()), "Verdict pending.");
});
