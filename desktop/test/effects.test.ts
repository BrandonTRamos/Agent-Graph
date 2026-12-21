import { mockIPC } from "@tauri-apps/api/mocks";
import { once } from "node:events";
import assert from "node:assert/strict";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { act, createElement as h } from "react";
import { createRoot } from "react-dom/client";
import { createServer } from "vite";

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
  const tabs = () => JSON.parse(localStorage.workspace).tabs;
  assert.deepEqual(tabs(), [1, 2]);
  await act(() => document.querySelector('[aria-label="Close tab 2"]').click());
  await render(Workspace, { active: 1 });
  assert.deepEqual(tabs(), [1]);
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
    document.querySelector('button[aria-label="Notifications"]').click(),
  );
  const panel = document.querySelector("dialog");
  assert.match(panel.textContent, /withdraw-on-reconnect/);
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
