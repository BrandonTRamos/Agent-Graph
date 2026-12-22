import {
  useState,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { PanelLeft, PanelRight, PanelBottom, X } from "lucide-react";
import { Tabs, tabPanel } from "./Tabs";
import { evidence, restricted, redact } from "./evidence";
import { Time, title } from "./presentation";
import type { Run, Activity } from "./service";

const defaults = {
  theme: "System",
  sidebar: true,
  details: true,
  bottom: false,
  height: 170,
  width: 195,
  panel: "Terminal",
  tabs: [] as number[],
};
type Layout = typeof defaults;
type Change = (patch: Partial<Layout>) => void;

function savedLayout(): Layout {
  try {
    // Before System, a layout was saved with only light: true or false.
    const { light, ...saved } = JSON.parse(
      localStorage.getItem("workspace") ?? "{}",
    );
    if (light !== undefined) saved.theme ??= light ? "Light" : "Dark";
    return { ...defaults, ...saved };
  } catch {
    return defaults;
  }
}

const systemLight = () => window.matchMedia("(prefers-color-scheme: light)");
function onSystemTheme(change: () => void) {
  const system = systemLight();
  system.addEventListener("change", change);
  return () => system.removeEventListener("change", change);
}

export function useLayout(active?: number) {
  const [layout, set] = useState(savedLayout);
  const system = useSyncExternalStore(
    onSystemTheme,
    () => systemLight().matches,
  );
  const light = layout.theme === "System" ? system : layout.theme === "Light";
  function change(patch: Partial<Layout>) {
    set((l) => ({ ...l, ...patch }));
  }
  useEffect(() => {
    if (active)
      set((current) =>
        current.tabs.includes(active)
          ? current
          : { ...current, tabs: [...current.tabs, active] },
      );
  }, [active]);
  useEffect(() => {
    localStorage.setItem("workspace", JSON.stringify(layout));
  }, [layout]);
  useEffect(() => {
    document.documentElement.classList.toggle("light", light);
  }, [light]);
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (
        !event.ctrlKey ||
        event.altKey ||
        event.defaultPrevented ||
        document.querySelector("dialog[open]")
      )
        return;
      if (event.key === "b" && !active) change({ sidebar: !layout.sidebar });
      else if (event.key === "i" && active)
        change({ details: !layout.details });
      else if (event.key === "j" && active) change({ bottom: !layout.bottom });
      else return;
      event.preventDefault();
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [active, layout]);
  return { layout, change };
}

interface Props {
  layout: Layout;
  change: Change;
}
export function Tools({
  layout,
  change,
  runs,
  active,
  open,
  back,
}: Props & {
  runs: Run[];
  active?: number;
  open: (id: number) => void;
  back: () => void;
}) {
  const visible = new Map(runs.map((r) => [r.id, r]));
  return (
    <div className="tools">
      {!active && (
        <button
          aria-label="Projects sidebar"
          title="Projects sidebar (Ctrl+B)"
          aria-pressed={layout.sidebar}
          onClick={() => change({ sidebar: !layout.sidebar })}
        >
          <PanelLeft />
        </button>
      )}
      <div className="run-tabs">
        {layout.tabs.map((id) => {
          const run = visible.get(id);
          return (
            run && (
              <div key={id} className="row">
                <button
                  aria-label={"Run tab #" + id}
                  title={title(run)}
                  aria-current={active === id}
                  onClick={() => open(id)}
                >
                  #{id}
                </button>
                <button
                  aria-label={"Close tab " + id}
                  onClick={() => {
                    if (active === id) back();
                    change({ tabs: layout.tabs.filter((t) => t !== id) });
                  }}
                >
                  <X />
                </button>
              </div>
            )
          );
        })}
      </div>
      {active && (
        <>
          <button
            aria-label="Bottom panel"
            title="Bottom panel (Ctrl+J)"
            aria-pressed={layout.bottom}
            onClick={() => change({ bottom: !layout.bottom })}
          >
            <PanelBottom />
          </button>
          <button
            aria-label="Inspector"
            title="Inspector (Ctrl+I)"
            aria-pressed={layout.details}
            onClick={() => change({ details: !layout.details })}
          >
            <PanelRight />
          </button>
        </>
      )}
      <select
        title="Theme"
        aria-label="Theme"
        value={layout.theme}
        onChange={(e) => change({ theme: e.target.value })}
      >
        <option>System</option>
        <option>Light</option>
        <option>Dark</option>
      </select>
    </div>
  );
}

function onWindowResize(change: () => void) {
  window.addEventListener("resize", change);
  return () => window.removeEventListener("resize", change);
}

export function Resize({
  horizontal = false,
  layout,
  change,
}: Props & { horizontal?: boolean }) {
  // The stylesheet caps the bottom panel at 38% of the window's height.
  const cap = useSyncExternalStore(onWindowResize, () =>
    Math.max(100, Math.round(window.innerHeight * 0.38)),
  );
  const min = horizontal ? 100 : 168,
    max = horizontal ? Math.min(440, cap) : 330;
  const value = Math.min(max, horizontal ? layout.height : layout.width);
  function adjust(n: number) {
    change({
      [horizontal ? "height" : "width"]: Math.min(
        max,
        Math.max(min, Math.round(n)),
      ),
    });
  }
  return (
    <div
      role="separator"
      tabIndex={0}
      className={horizontal ? "grip horizontal" : "grip"}
      aria-label={horizontal ? "Panel height" : "Sidebar width"}
      aria-orientation={horizontal ? "horizontal" : "vertical"}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      onKeyDown={(e) => {
        if (e.key === (horizontal ? "ArrowUp" : "ArrowRight"))
          adjust(value + 10);
        if (e.key === (horizontal ? "ArrowDown" : "ArrowLeft"))
          adjust(value - 10);
      }}
      onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        adjust(
          horizontal
            ? e.currentTarget.parentElement!.getBoundingClientRect().bottom -
                e.clientY
            : e.clientX,
        );
      }}
    />
  );
}

export function Bottom({
  events,
  layout,
  change,
}: Props & { events: Activity[] }) {
  // Agent tool output is nested. Keep its exit status local to this view:
  // completing a tool does not finish the Agent Step in Replay.
  const list = events
    .map((e) => {
      if (
        (e.kind !== "agentTerminal" && e.kind !== "agentToolResult") ||
        !e.data ||
        restricted(e.data)
      )
        return e;
      const { stdout, stderr, exitCode, timedOut } = e.data;
      return { ...e, stdout, stderr, exitCode, timedOut };
    })
    .filter(
      (e) =>
        !restricted(e) &&
        (layout.panel === "Logs" ||
          (layout.panel === "Terminal"
            ? e.stdout != null ||
              e.stderr != null ||
              e.exitCode != null ||
              e.timedOut
            : e.error ||
              e.timedOut ||
              e.exitCode ||
              /failed|rejected|timeout|stalled|rateLimit|authentication|deploymentUnknown/i.test(
                e.kind,
              ))),
    );
  const id = useId();
  const output = useRef<HTMLDivElement>(null);
  const [following, follow] = useState(true);
  const last = list.at(-1)?.seq;
  useLayoutEffect(() => {
    if (following && output.current)
      output.current.scrollTop = output.current.scrollHeight;
  }, [following, last, layout.panel, layout.height]);
  return (
    <div className="bottom" style={{ height: layout.height }}>
      <Resize layout={layout} change={change} horizontal />
      <div className="tabs row">
        <Tabs
          id={id}
          label="Output"
          names={["Terminal", "Logs", "Diagnostics"]}
          selected={layout.panel}
          select={(panel) => change({ panel })}
        />
        <button className="follow" onClick={() => follow(!following)}>
          {following ? "Stop following output" : "Resume following output"}
        </button>
        <button
          aria-label="Close panel"
          onClick={() => change({ bottom: false })}
        >
          <X />
        </button>
      </div>
      <div className="output" ref={output} {...tabPanel(id, layout.panel)}>
        {!list.length && (
          <p>
            No{" "}
            {layout.panel === "Terminal"
              ? "command output"
              : layout.panel.toLowerCase()}{" "}
            recorded
          </p>
        )}
        {list.map((e) => (
          <div key={e.seq}>
            <Time at={e.at} /> · {redact(e.stepId)}{" "}
            {e.branchId && " · " + redact(e.branchId)} · {redact(e.kind)}{" "}
            {e.exitCode != null && " · Exit " + e.exitCode}
            {layout.panel === "Terminal" &&
              e.timedOut &&
              " · Command timed out"}
            {layout.panel !== "Terminal" && (
              <div>
                {redact(
                  e.error ??
                    e.message ??
                    e.reason ??
                    (e.timedOut ? "Command timed out" : ""),
                )}
              </div>
            )}
            {e.stdout != null && <div>{evidence(e.stdout)}</div>}
            {e.stderr != null && (
              <div className="failed">{evidence(e.stderr)}</div>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
