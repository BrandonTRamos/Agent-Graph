/// <reference types="vite/client" />
// A service-free page that renders the real editor and canvas from a
// Workflow file. scripts/canvas_screenshots.mjs uses it with a headless
// browser. Parameters: file (name without .workflow.json), select (a Step
// ID, Loop ID or `step:reviewer:0`) and view (editor or canvas).
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import WorkflowEditor from "./editor/WorkflowEditor";
import { WorkflowPicture } from "./canvas/WorkflowPicture";
import { present } from "./canvas/presentation";
import type { Definition, Workflow } from "./editor/definition";
import "./style.css";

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
    </main>
  );
}

function Page() {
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
