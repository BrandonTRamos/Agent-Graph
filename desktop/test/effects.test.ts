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
