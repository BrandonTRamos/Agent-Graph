import { invokeOperation as invoke } from "./service";
import { useEffect, useState } from "react";
import { GitBranch } from "lucide-react";
import type { Run } from "./service";
import "./projects.css";

type Mode = "isolated" | "current" | "existing";
export interface Workspace {
  project: number;
  source: string;
  path: string;
  base: string;
  branch: string;
  target: string;
  mode: Mode;
  retentionDays: number;
  cleaned: boolean;
  recovered: boolean;
}
interface Project {
  id: number;
  path: string;
  error?: string;
  branches: string[];
  branch: string | null;
  head: string;
  dirty: boolean;
}
interface Inspection {
  dirty: boolean;
  head: string;
  branch: string | null;
  retainUntil: number | null;
  blocked: string | null;
}

function request<T>(op: import("./service").ProjectOp, fields: object = {}) {
  return invoke<T>("act", { operation: { op, ...fields } });
}

function Readiness({ project }: { project: number }) {
  const [result, show] = useState<string[]>([]);
  async function check() {
    show(["Checking…"]);
    const [providers, github] = await Promise.allSettled([
      request<
        Record<
          string,
          { installed: boolean; signedIn?: boolean; reason?: string }
        >
      >("providers"),
      request<{
        repositories: {
          repository: string;
          ready: boolean;
          canPush: boolean;
        }[];
      }>("githubReadiness", { project }),
    ]);
    show([
      ...(providers.status === "fulfilled"
        ? Object.entries(providers.value).map(
            ([name, p]) =>
              name +
              " · " +
              (p.reason ??
                (!p.installed
                  ? "Missing CLI"
                  : p.signedIn
                    ? "Signed in"
                    : "Sign in required")),
          )
        : ["Provider check unavailable"]),
      ...(github.status === "fulfilled" && github.value.repositories.length
        ? github.value.repositories.map(
            (r) =>
              r.repository +
              " · " +
              (r.ready
                ? r.canPush
                  ? "GitHub push available"
                  : "GitHub read access"
                : "Check GitHub sign-in"),
          )
        : ["Configure private github.json for this Project"]),
    ]);
  }
  return (
    <>
      <button type="button" onClick={() => void check()}>
        Check providers and GitHub
      </button>
      <div aria-live="polite">
        {result.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
    </>
  );
}
export function Projects({
  connected,
  select,
}: {
  connected: boolean;
  select: (id: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<Project[]>([]);
  const [selected, setSelected] = useState<number>();
  const [mode, setMode] = useState<Mode>("isolated");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, reload] = useState(0);
  const project = list.find((p) => p.id === selected) ?? list[0];
  useEffect(() => {
    if (!open || !connected) return;
    let active = true;
    request<{ projects: Project[] }>("projects")
      .then(({ projects }) => {
        if (active) setList(projects);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [connected, open, refresh]);

  async function submit(task: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await task();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <details
      className="projects"
      open={open}
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>Projects</summary>
      <fieldset disabled={busy || !connected}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const form = e.currentTarget;
            const path = new FormData(form).get("repository");
            void submit(async () => {
              const { project } = await request<{ project: Project }>(
                "registerProject",
                { path },
              );
              setSelected(project.id);
              reload((n) => n + 1);
              setMode("isolated");
              form.reset();
            });
          }}
        >
          <input
            name="repository"
            required
            aria-label="Repository path"
            placeholder="/home/user/project"
          />
          <button>Register</button>
          <button
            type="button"
            onClick={() => {
              setError("");
              reload((n) => n + 1);
            }}
          >
            Refresh
          </button>
        </form>
        {error && <p role="alert">{error}</p>}
        {project && (
          <>
            <label>
              Repository
              <select
                value={project.id}
                onChange={(e) => {
                  setSelected(Number(e.target.value));
                  setMode("isolated");
                  setError("");
                }}
              >
                {list.map((p) => (
                  <option value={p.id} key={p.id}>
                    {p.path}
                  </option>
                ))}
              </select>
            </label>
            {project.error ? (
              <p role="alert">{project.error}</p>
            ) : (
              <>
                <p>
                  {project.branch ?? "Detached HEAD"} ·{" "}
                  {project.head.slice(0, 12)} ·{" "}
                  {project.dirty ? "Uncommitted changes" : "Clean files"}
                </p>
                <Readiness key={project.id} project={project.id} />
                <form
                  key={project.id}
                  onSubmit={(e) => {
                    e.preventDefault();
                    const data = new FormData(e.currentTarget);
                    void submit(async () => {
                      const { run } = await request<{ run: Run }>(
                        "startProject",
                        {
                          project: project.id,
                          mode,
                          branch: data.get("branch"),
                          seconds: Number(data.get("seconds")),
                          retentionDays:
                            mode === "isolated"
                              ? Number(data.get("days"))
                              : undefined,
                        },
                      );
                      select(run.id);
                      setOpen(false);
                    });
                  }}
                >
                  <label>
                    Workspace
                    <select
                      value={mode}
                      onChange={(e) => setMode(e.target.value as Mode)}
                    >
                      <option value="isolated">Isolated</option>
                      <option value="existing">Existing branch</option>
                      <option value="current">Current checkout</option>
                    </select>
                  </label>
                  {mode !== "current" && (
                    <label>
                      {mode === "existing" ? "Branch" : "Base"}
                      <select
                        name="branch"
                        required
                        defaultValue={project.branch ?? ""}
                      >
                        {!project.branch && (
                          <option value="">Select branch</option>
                        )}
                        {project.branches.map((b) => (
                          <option key={b}>{b}</option>
                        ))}
                      </select>
                    </label>
                  )}
                  {mode === "isolated" && (
                    <label>
                      Keep failed or cancelled work (days)
                      <input
                        name="days"
                        type="number"
                        min={0}
                        max={65535}
                        required
                        defaultValue={7}
                      />
                    </label>
                  )}
                  <label>
                    Wait (s)
                    <input
                      name="seconds"
                      type="number"
                      min={1}
                      max={86400}
                      required
                      defaultValue={30}
                    />
                  </label>
                  <button className="primary">Start project Run</button>
                </form>
                {mode === "current" && (
                  <p>
                    Steps use your original checkout, including any local
                    changes.
                  </p>
                )}
                {mode === "existing" && (
                  <p>
                    Continue the branch in a private copy. The source stays
                    untouched.
                  </p>
                )}
              </>
            )}
          </>
        )}
      </fieldset>
    </details>
  );
}

export function WorkspacePanel({
  run,
  connected,
}: {
  run: Run;
  connected: boolean;
}) {
  const ws = run.workspace;
  const [info, setInfo] = useState<Inspection>();
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refresh, reload] = useState(0);
  useEffect(() => {
    if (!connected || !ws || ws.cleaned) return;
    let active = true;
    setInfo(undefined);
    setConfirm(false);
    request<Inspection>("inspectWorkspace", { id: run.id })
      .then((data) => {
        if (active) setInfo(data);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [run.id, run.status, ws?.cleaned, ws?.recovered, connected, refresh]);
  if (!ws) return null;
  async function change(op: import("./service").ProjectOp) {
    setBusy(true);
    setError("");
    setConfirm(false);
    try {
      await request(op, { id: run.id });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      reload((n) => n + 1);
    }
  }
  const finished = run.finishedAt != null;
  const owned = ws.mode !== "current";
  return (
    <section className="workspace">
      <h3>
        <GitBranch /> Workspace · Run #{run.id}
      </h3>
      <div>
        <strong>
          {
            {
              isolated: "Isolated",
              existing: "Existing branch",
              current: "Current checkout",
            }[ws.mode]
          }{" "}
          · {ws.branch}
        </strong>
        <p>
          {ws.source} · {ws.target} @ {ws.base.slice(0, 12)}
        </p>
        {ws.cleaned ? (
          <p>Workspace cleaned</p>
        ) : (
          <>
            <code>{ws.path}</code>
            {info && (
              <p>
                {info.branch ?? "Detached HEAD"} @ {info.head.slice(0, 12)} ·{" "}
                {info.dirty ? "Uncommitted changes" : "Clean files"} ·{" "}
                {info.blocked ?? "Eligible for cleanup"}
              </p>
            )}
            <p>
              {ws.recovered
                ? "Recovered · Kept until manual cleanup"
                : ws.mode !== "isolated"
                  ? "Automatic cleanup disabled"
                  : info?.retainUntil != null
                    ? "Retain until " +
                      new Date(info.retainUntil).toLocaleString()
                    : "Clean after merge · Keep failed or cancelled work for " +
                      ws.retentionDays +
                      " days"}
            </p>
            {error && <p role="alert">{error}</p>}
            <fieldset disabled={!connected || busy}>
              <button
                onClick={() => {
                  setError("");
                  reload((n) => n + 1);
                }}
              >
                Inspect
              </button>
              {owned && finished && !ws.recovered && (
                <button onClick={() => change("recoverWorkspace")}>
                  Recover Workspace
                </button>
              )}
              {owned &&
                finished &&
                info &&
                !info.blocked &&
                (confirm ? (
                  <>
                    <button
                      className="cancel"
                      onClick={() => change("cleanWorkspace")}
                    >
                      Confirm cleanup
                    </button>
                    <button onClick={() => setConfirm(false)}>Keep</button>
                  </>
                ) : (
                  <button onClick={() => setConfirm(true)}>Clean up</button>
                ))}
            </fieldset>
            {confirm && (
              <p>
                Remove the private checkout and its branch. This Run can no
                longer retry.
              </p>
            )}
            {owned && finished && !ws.recovered && (
              <p>
                Recover to keep this directory and continue working at the path
                above.
              </p>
            )}
          </>
        )}
      </div>
    </section>
  );
}
