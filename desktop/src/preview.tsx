/// <reference types="vite/client" />
// A service-free page that renders the real editor and canvas from a
// Workflow file, or a recorded Run. scripts/canvas_screenshots.mjs uses it
// with a headless browser. Parameters: file (name without .workflow.json),
// select (a Step ID, Loop ID or `step:reviewer:0`) and view (editor or
// canvas). A Run takes run (review-running, split-verdict or legacy-<id>),
// optionally focus (the seq of an event to inspect) and at (the seq Replay
// stops at).
import { flushSync } from "react-dom";
import { Suspense, useState } from "react";
import { createRoot } from "react-dom/client";
import WorkflowEditor from "./editor/WorkflowEditor";
import { WorkflowPicture } from "./canvas/WorkflowPicture";
import { present } from "./canvas/presentation";
import type { Definition, Workflow } from "./editor/definition";
import Inspector from "./Inspector";
import { Modes, Scrubber } from "./Replay";
import { atEvent } from "./replayState";
import { Status } from "./presentation";
import { reviewRunning, splitVerdict } from "../test/runs";
import legacy from "../../service/tests/fixtures/legacy-runs.json";
import type { Activity, Run } from "./service";
import "./style.css";
import "./shell.css";

const modules = import.meta.glob<Definition>(
  [
    "../../docs/design/*.workflow.json",
    "../../examples/*.workflow.json",
    "../../.agent-graph/workflows/*.workflow.json",
    "../test/fixtures/*.workflow.json",
  ],
  { eager: true, import: "default" },
);
const files = Object.fromEntries(
  Object.entries(modules).map(([path, definition]) => [
    path
      .split("/")
      .pop()!
      .replace(/\.workflow\.json$/, ""),
    definition,
  ]),
);

const params = new URLSearchParams(location.search);
const name = params.get("file") ?? "";
const definition = files[name];

// Stand in for the desktop service: load returns the file, validate passes
// and save keeps the draft in memory.
let saved: Workflow = { revision: "preview", definition, files: {} };
const providers = {
  codex: ["gpt-5", "gpt-6.3-astra"],
  claude: ["claude-sonnet-4-5", "claude-opus-5-5", "claude-haiku-5-5"],
  agy: ["gemini-4-neon-high"],
};
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  async invoke(_: string, args: { operation: Record<string, unknown> }) {
    const operation = args.operation;
    switch (operation.op) {
      case "loadWorkflow":
        return saved;
      case "validateWorkflow":
        return { valid: true };
      case "saveWorkflow":
        saved = {
          ...saved,
          revision: saved.revision + "+",
          definition: operation.definition as Definition,
        };
        return saved;
      case "providers":
        return Object.fromEntries(
          Object.entries(providers).map(([id, models]) => [
            id,
            {
              installed: true,
              signedIn: true,
              actions: [],
              models: models.map((model) => ({
                id: model,
                efforts: ["low", "medium", "high"],
              })),
            },
          ]),
        );
      default:
        throw new Error("Not available in the preview");
    }
  },
  transformCallback: () => 0,
  unregisterCallback: () => {},
};

function Index() {
  return (
    <main style={{ padding: 24 }}>
      <h1>Workflow canvas preview</h1>
      <ul>
        {Object.keys(files).map((file) => (
          <li key={file}>
            <a href={"?file=" + file}>{file}</a> ·{" "}
            <a href={"?view=canvas&file=" + file}>canvas only</a>
          </li>
        ))}
      </ul>
      <h2>Runs</h2>
      <ul>
        {Object.keys(recorded).map((run) => (
          <li key={run}>
            <a href={"?run=" + run}>{run}</a>
          </li>
        ))}
      </ul>
    </main>
  );
}

const recorded: Record<string, () => { run: Run; events: Activity[] }> = {
  "review-running": () =>
    reviewRunning({ definition: files["workflow-editor"] as never }),
  "split-verdict": () =>
    splitVerdict({ definition: files["workflow-editor"] as never }),
};
for (const row of legacy.runs as unknown as { id: number; state: Run }[])
  recorded["legacy-" + row.id] = () => ({
    run: row.state,
    events: (legacy.events as unknown as Activity[]).filter(
      (e) => e.runId === row.id,
    ),
  });

// The Run screen as the app draws it, without the service.
function RunPage({ run, events }: { run: Run; events: Activity[] }) {
  const history = events.map((e, i) => ({ ...e, seq: e.seq ?? i + 1 }));
  const seq = (name: string) => {
    const value = params.get(name);
    return value === null ? undefined : Number(value);
  };
  const [cursor, setCursor] = useState(seq("at"));
  const index = history.findIndex((e) => e.seq === cursor);
  const current = history[index];
  const shown = current ? history.slice(0, index + 1) : history;
  const state = current ? atEvent(run, shown) : run;
  const focus = history.find((e) => e.seq === seq("focus"));
  const [destination] = useState(() => ({
    step: params.get("select") ?? undefined,
    event: focus,
  }));
  return (
    <main>
      <header>
        <div className="copy">
          <small>
            {run.project ?? "Local"} / {run.workflow ?? "Workflow"} / Run #
            {run.id}
          </small>
          <h1>{run.title ?? "Run #" + run.id}</h1>
        </div>
        <Status value={state.status} />
        <Modes
          replaying={!!current}
          available={history.length}
          seek={(i) => setCursor(i === undefined ? undefined : history[i]?.seq)}
        />
      </header>
      {current && (
        <Scrubber
          event={current}
          index={index}
          count={history.length}
          seek={(i) => setCursor(i === undefined ? undefined : history[i]?.seq)}
        />
      )}
      <Suspense>
        <Inspector
          key={run.id}
          run={state}
          events={shown}
          cursor={current}
          destination={destination}
          onSelection={() => {}}
        />
      </Suspense>
      <footer>
        <Status value="connected" />
        Coordinator · {run.coordinator} · Preview
      </footer>
    </main>
  );
}

function Page() {
  const make = recorded[params.get("run") ?? ""];
  if (make) return <RunPage {...make()} />;
  if (!definition) return <Index />;
  if (params.get("view") === "canvas")
    return (
      <div style={{ position: "fixed", inset: 0 }}>
        <WorkflowPicture
          picture={present(definition)}
          selected={params.get("select") ?? undefined}
        />
      </div>
    );
  return (
    <dialog
      open
      className="editor"
      style={{ position: "fixed", inset: 0, margin: 0 }}
    >
      <WorkflowEditor
        source={{ file: name + ".workflow.json" }}
        initial={saved}
        disabled={false}
        selectedStep={params.get("select") ?? undefined}
        onExit={() => {}}
      />
    </dialog>
  );
}

// Let scripts/canvas_interactions.mjs read what the editor saved.
(window as unknown as Record<string, unknown>).__previewSaved = () => saved;

const root = createRoot(document.getElementById("root")!);
// Render before the load event so a headless screenshot sees the page.
flushSync(() => root.render(<Page />));
