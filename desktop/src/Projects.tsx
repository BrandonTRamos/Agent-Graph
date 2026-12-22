import { invokeOperation } from "./service";
import { useEffect, useLayoutEffect, useState } from "react";
import { FolderGit2, GitBranch, Play, RefreshCw } from "lucide-react";
import type { ProjectOp, Run } from "./service";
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
export interface Project {
  workflows?: string[];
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
  inspectionError?: string;
  cleanupPending?: boolean;
  head: string | null;
  branch: string | null;
  retainUntil: number | null;
  blocked: string | null;
}

function Readiness({ project }: { project: number }) {
  const [result, show] = useState<string[]>([]);
  async function check() {
    show(["Checking…"]);
    const [providers, github] = await Promise.allSettled([
      invokeOperation<
        Record<
          string,
          { installed: boolean; signedIn?: boolean; reason?: string }
        >
      >({ op: "providers" }),
      invokeOperation<{
        repositories: {
          repository: string;
          ready: boolean;
          canPush: boolean;
        }[];
      }>({ op: "githubReadiness", project }),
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
      <button className="btn" type="button" onClick={() => void check()}>
        Check providers &amp; GitHub
      </button>
      <div className="readiness" aria-live="polite">
        {result.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
    </>
  );
}
export function projectName(path: string) {
  return path.split("/").pop() || path;
}

export function useProjects(connected: boolean) {
  const [list, setList] = useState<Project[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [refresh, reload] = useState(0);

  useEffect(() => {
    if (!connected) return;
    let active = true;
    setLoading(true);
    setError("");
    invokeOperation<{ projects: Project[] }>({ op: "projects" })
      .then(({ projects }) => {
        if (active) setList(projects);
      })
      .catch((e) => {
        if (active) setError(String(e));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [connected, refresh]);

  return {
    list,
    error,
    loading,
    version: refresh,
    refresh: () => reload((n) => n + 1),
  };
}

export function Projects({
  connected,
  registry,
  filter,
  select,
  onRegistered,
  viewWorkflows,
}: {
  connected: boolean;
  registry: ReturnType<typeof useProjects>;
  filter: string;
  select: (id: number) => void;
  onRegistered: (path: string) => void;
  viewWorkflows: (path: string) => void;
}) {
  const [selected, setSelected] = useState(filter);
  const [sampleError, setSampleError] = useState("");
  const [mode, setMode] = useState<Mode>("isolated");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setSelected(filter);
    setMode("isolated");
    setSampleError("");
  }, [filter]);
  const list = registry.list.filter((p) => !filter || p.path === filter);
  const project = registry.list.find((p) => p.path === selected && !p.error);

  async function submit(task: () => Promise<void>, report = setError) {
    setBusy(true);
    report("");
    try {
      await task();
    } catch (e) {
      report(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="dashboard projects">
      <section>
        <h2>Register Project</h2>
        <fieldset className="box summary" disabled={busy || !connected}>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const form = e.currentTarget;
              const path = new FormData(form).get("repository");
              void submit(async () => {
                const { project } = await invokeOperation<{ project: Project }>(
                  { op: "registerProject", path },
                );
                setSelected(project.path);
                onRegistered(project.path);
                setSampleError("");
                registry.refresh();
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
            <button className="btn primary">Register</button>
            <button
              className="btn"
              type="button"
              onClick={() => {
                setError("");
                registry.refresh();
              }}
            >
              <RefreshCw /> Refresh
            </button>
          </form>
        </fieldset>
        {(error || registry.error) && (
          <p role="alert">{error || registry.error}</p>
        )}
      </section>
      <section>
        <h2>
          Registered projects <span className="count">{list.length}</span>
        </h2>
        {list.map((p) => (
          <div className="box summary project-card" key={p.id}>
            <span className="symbol">
              <FolderGit2 />
            </span>
            <div className="copy">
              <b>{projectName(p.path)}</b>
              <small>{p.path}</small>
              {p.error ? (
                <p role="alert">{p.error}</p>
              ) : (
                <div className="row project-meta">
                  <GitBranch /> {p.branch ?? "Detached HEAD"} ·{" "}
                  <code>{p.head.slice(0, 10)}</code>
                  <span
                    className={p.dirty ? "status paused" : "status succeeded"}
                  >
                    <i />
                    {p.dirty ? "Dirty" : "Clean"}
                  </span>
                  · {p.workflows?.length ?? 0}{" "}
                  {p.workflows?.length === 1
                    ? "workflow file"
                    : "workflow files"}
                </div>
              )}
            </div>
            <button className="btn" onClick={() => viewWorkflows(p.path)}>
              View workflows
            </button>
            {!p.error && (
              <fieldset disabled={!connected}>
                <Readiness project={p.id} />
              </fieldset>
            )}
          </div>
        ))}
        {!list.length && !registry.error && (
          <p className="box empty">
            {!connected
              ? "Waiting for service…"
              : registry.loading
                ? "Loading projects…"
                : filter
                  ? "No registered project matches this filter."
                  : "Register a Git checkout above to see its workflows."}
          </p>
        )}
      </section>
      <details className="box summary test-service">
        <summary>Test service (Wait sample)</summary>
        <fieldset disabled={busy || !connected}>
          <label>
            Repository
            <select
              value={project?.path ?? ""}
              onChange={(e) => {
                setSelected(e.target.value);
                setMode("isolated");
                setSampleError("");
              }}
            >
              <option value="">Local (no repository)</option>
              {registry.list
                .filter((p) => !p.error)
                .map((p) => (
                  <option key={p.id}>{p.path}</option>
                ))}
            </select>
          </label>
          <form
            key={project?.id ?? "local"}
            onSubmit={(e) => {
              e.preventDefault();
              const data = new FormData(e.currentTarget);
              void submit(async () => {
                const seconds = Number(data.get("seconds"));
                const { run } = project
                  ? await invokeOperation<{ run: Run }>({
                      op: "startProject",
                      project: project.id,
                      mode,
                      branch: data.get("branch"),
                      seconds,
                      retentionDays:
                        mode === "isolated"
                          ? Number(data.get("days"))
                          : undefined,
                    })
                  : await invokeOperation<{ run: Run }>({
                      op: "start",
                      seconds,
                    });
                select(run.id);
              }, setSampleError);
            }}
          >
            {project && (
              <>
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
              </>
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
            <button className="btn primary">
              <Play />
              {project ? "Start project Run" : "Start Run"}
            </button>
          </form>
          {sampleError && <p role="alert">{sampleError}</p>}
          {project && mode === "current" && (
            <p>
              Steps use your original checkout, including any local changes.
            </p>
          )}
          {project && mode === "existing" && (
            <p>
              Continue the branch in a private copy. The source stays untouched.
            </p>
          )}
        </fieldset>
      </details>
    </div>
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
  const hasWorkspace = !!ws;
  const cleaned = ws?.cleaned;
  const [expanded, setExpanded] = useState(false);
  const [info, setInfo] = useState<Inspection>();
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refresh, reload] = useState(0);
  // Clear the last inspection before the browser paints, so its Clean up button
  // never appears beside a newer Workspace state.
  useLayoutEffect(() => {
    if (!expanded || !connected || !hasWorkspace) return;
    let active = true;
    setInfo(undefined);
    setConfirm(false);
    invokeOperation<Inspection>({ op: "inspectWorkspace", id: run.id })
      .then((data) => {
        if (active) {
          setInfo(data);
          if (cleaned) setError("");
        }
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [
    expanded,
    run.id,
    run.status,
    hasWorkspace,
    cleaned,
    ws?.recovered,
    connected,
    refresh,
  ]);
  if (!ws) return null;
  async function change(op: ProjectOp) {
    setBusy(true);
    setError("");
    setConfirm(false);
    try {
      await invokeOperation({ op, id: run.id });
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
    <details
      className="workspace"
      onToggle={(e) => setExpanded(e.currentTarget.open)}
    >
      <summary>
        <GitBranch /> Workspace ·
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
        {ws.cleaned &&
          (info?.cleanupPending === false
            ? " · Cleaned"
            : info?.cleanupPending
              ? " · Cleanup pending"
              : " · Cleanup committed")}
        {error && " · Check workspace"}
      </summary>
      <div>
        <p>
          {ws.source} · {ws.target} @ {ws.base.slice(0, 12)}
        </p>
        {ws.cleaned ? (
          <>
            {info?.cleanupPending === false && <p>Workspace cleaned</p>}
            {info?.cleanupPending && (
              <>
                <p>{info.blocked}</p>
                <button
                  disabled={!connected || busy}
                  onClick={() => change("cleanWorkspace")}
                >
                  Retry removal
                </button>
              </>
            )}
            {error && <p role="alert">{error}</p>}
          </>
        ) : (
          <>
            <code>{ws.path}</code>
            {info && (
              <p>
                {info.branch ?? "Detached HEAD"} ·{" "}
                {info.head && (
                  <>
                    {info.head.slice(0, 12)} ·{" "}
                    {info.inspectionError
                      ? "File status unknown"
                      : info.dirty
                        ? "Uncommitted changes"
                        : "Clean files"}{" "}
                    ·{" "}
                  </>
                )}
                {info.inspectionError &&
                  info.inspectionError !== info.blocked && (
                    <>{info.inspectionError} · </>
                  )}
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
                info?.head &&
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
    </details>
  );
}
