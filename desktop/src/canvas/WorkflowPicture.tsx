import {
  memo,
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  ChevronLeft,
  ChevronRight,
  Maximize,
  Minus,
  Plus,
  ShieldCheck,
} from "lucide-react";
import { Glyph, Return, StatusMark, Tile } from "./icons";
import type { Card, Edge, Picture, Point, Tag } from "./presentation";
import {
  measured,
  unsaid,
  type CardRun,
  type LoopRun,
  type RunView,
} from "./runState";
import { fitView, initialView, MAX_ZOOM, MIN_ZOOM, type View } from "./view";
import "./canvas.css";

export const STEP_MIME = "application/x-agent-graph-step";
const STRIP = 43;

// Card renders so far, counted only under automation: the benchmark reads it
// to check that an event redraws only the cards whose state changed.
const renders =
  typeof navigator !== "undefined" && navigator.webdriver
    ? ((
        globalThis as { agentGraphRenders?: { cards: number } }
      ).agentGraphRenders = { cards: 0 })
    : undefined;

interface Props {
  picture: Picture;
  // A card ID, or a Loop ID for its tag.
  selected?: string;
  // Run state drawn over the picture: Live and Replay.
  run?: RunView;
  // Where to keep the reader's viewport between visits.
  viewKey?: string;
  editable?: boolean;
  onSelectCard?: (card: Card) => void;
  onSelectTag?: (loop: string) => void;
  onSelectEdge?: (edge: Edge) => void;
  onClear?: () => void;
  onConnect?: (from: Card, to: Card) => void;
  // Which cards a connection may start from, and which it may reach.
  canStart?: (card: Card) => boolean;
  canLink?: (from: Card, to: Card) => boolean;
  // A Step dragged from the library, dropped after a card or on empty space.
  onDropStep?: (kind: string, after?: Card) => void;
  children?: ReactNode;
}

function savedView(key?: string): View | undefined {
  if (!key) return;
  try {
    const v = JSON.parse(localStorage.getItem(key) ?? "null");
    if (v && [v.x, v.y, v.zoom].every(Number.isFinite) && v.zoom > 0) return v;
  } catch {
    /* Open fresh if an old setting is unreadable. */
  }
}

export function WorkflowPicture({
  picture: drawn,
  selected,
  run,
  viewKey,
  editable = false,
  onSelectCard,
  onSelectTag,
  onSelectEdge,
  onClear,
  onConnect,
  canStart = () => true,
  canLink = () => true,
  onDropStep,
  children,
}: Props) {
  // Geometry as the reader sees it, with each Loop tag at its Run width.
  const picture = useMemo(
    () => measured(drawn, run?.loops),
    [drawn, run?.loops],
  );
  const stage = useRef<HTMLDivElement>(null);
  // The viewport was not saved: open on the selection.
  const fresh = useRef(false);
  const [view, setView] = useState<View>();
  const [width, setWidth] = useState(0);
  const viewRef = useRef(view);
  viewRef.current = view;
  const [wire, setWire] = useState<{ from: Card; to?: Point; held: boolean }>();
  const wireRef = useRef(wire);
  wireRef.current = wire;
  const gesture = useRef<{
    x: number;
    y: number;
    moved: boolean;
    view: View;
    pan: boolean;
  }>(undefined);
  // Cards and tags keep one handler each, so a new callback from the parent
  // never redraws them.
  const latest = useRef({ onSelectCard, onSelectTag, onSelectEdge, onConnect });
  latest.current = { onSelectCard, onSelectTag, onSelectEdge, onConnect };

  // A hidden stage may first become measurable after a new Watch frame.
  // Fit the latest picture once, then keep the reader's viewport.
  const measure = useEffectEvent((el: HTMLDivElement) => {
    setWidth(el.clientWidth);
    const height = el.clientHeight - (run ? STRIP : 0);
    if (viewRef.current || !el.clientWidth || height <= 0) return;
    const saved = savedView(viewKey);
    fresh.current = !saved;
    setView(saved ?? initialView(picture, el.clientWidth, height));
  });
  useLayoutEffect(() => {
    const el = stage.current!;
    measure(el);
    const observer = new ResizeObserver(() => measure(el));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // The editor floats its tools over the canvas; a Run keeps them in a
  // strip along the bottom that no card enters.
  const floating = !run;
  const strip = floating ? 0 : STRIP;
  // Bring a card or Loop tag fully into view, when it is not, by the
  // shortest slide. Keyboard focus and a new selection reveal their card.
  const reveal = useCallback(
    (id?: string) => {
      const el = stage.current;
      const v = viewRef.current;
      const box =
        picture.cards.find((c) => c.id === id) ??
        picture.tags.find((t) => t.loop === id);
      if (!el || !v || !box) return;
      // Keep clear of the edges and of the zoom tools along the bottom.
      const shift = (
        from: number,
        size: number,
        room: number,
        before: number,
        after: number,
      ) => {
        if (size + before + after > room || from < before) return before - from;
        if (from + size > room - after) return room - after - from - size;
        return 0;
      };
      const dx = shift(
        v.x + box.x * v.zoom,
        box.width * v.zoom,
        el.clientWidth,
        16,
        16,
      );
      const dy = shift(
        v.y + box.y * v.zoom,
        box.height * v.zoom,
        el.clientHeight - strip,
        16,
        floating ? 72 : 16,
      );
      if (dx || dy) setView({ ...v, x: v.x + dx, y: v.y + dy });
    },
    [picture, floating, strip],
  );
  const pressed = useRef(false);
  const shown = useRef(selected);
  useEffect(() => {
    // A saved viewport opens as the reader left it; a fresh one brings the
    // selection into view.
    if (fresh.current && view) {
      fresh.current = false;
      reveal(selected);
    }
    if (shown.current === selected) return;
    shown.current = selected;
    reveal(selected);
  }, [selected, reveal, view]);

  // Save the viewport once it settles, and on leaving before it has.
  const unsaved = useRef(false);
  useEffect(() => {
    if (!viewKey || !view) return;
    unsaved.current = true;
    const timer = setTimeout(() => {
      localStorage.setItem(viewKey, JSON.stringify(view));
      unsaved.current = false;
    }, 150);
    return () => clearTimeout(timer);
  }, [viewKey, view]);
  useEffect(
    () => () => {
      if (!viewKey || !unsaved.current || !viewRef.current) return;
      localStorage.setItem(viewKey, JSON.stringify(viewRef.current));
      unsaved.current = false;
    },
    [viewKey],
  );

  useEffect(() => {
    const el = stage.current!;
    function wheel(e: WheelEvent) {
      const current = viewRef.current;
      if (!current) return;
      e.preventDefault();
      if (e.ctrlKey || e.metaKey) {
        const rect = el.getBoundingClientRect();
        zoomAt(
          current,
          Math.exp(-e.deltaY * 0.002),
          e.clientX - rect.left,
          e.clientY - rect.top,
        );
      } else if (e.shiftKey && !e.deltaX)
        // A plain mouse wheel pans sideways with Shift.
        setView({ ...current, x: current.x - e.deltaY });
      else
        setView({
          ...current,
          x: current.x - e.deltaX,
          y: current.y - e.deltaY,
        });
    }
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  function zoomAt(current: View, factor: number, x?: number, y?: number) {
    const el = stage.current!;
    const px = x ?? el.clientWidth / 2;
    const py = y ?? el.clientHeight / 2;
    const zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, current.zoom * factor));
    setView({
      zoom,
      x: px - ((px - current.x) * zoom) / current.zoom,
      y: py - ((py - current.y) * zoom) / current.zoom,
    });
  }

  function toWorld(clientX: number, clientY: number): Point {
    const rect = stage.current!.getBoundingClientRect();
    const v = viewRef.current!;
    return {
      x: (clientX - rect.left - v.x) / v.zoom,
      y: (clientY - rect.top - v.y) / v.zoom,
    };
  }

  function cardAt(clientX: number, clientY: number) {
    const target = document
      .elementFromPoint(clientX, clientY)
      ?.closest<HTMLElement>("[data-card]");
    return picture.cards.find((c) => c.id === target?.dataset.card);
  }

  const finishWire = useCallback((target?: Card) => {
    const current = wireRef.current;
    if (
      current &&
      target &&
      target.role !== "start" &&
      target.id !== current.from.id
    )
      latest.current.onConnect?.(current.from, target);
    setWire(undefined);
  }, []);

  const selectCard = useCallback(
    (card: Card) => {
      const current = wireRef.current;
      if (current && !current.held) return finishWire(card);
      latest.current.onSelectCard?.(card);
    },
    [finishWire],
  );
  const selectTag = useCallback(
    (loop: string) => latest.current.onSelectTag?.(loop),
    [],
  );
  const selectEdge = useCallback(
    (edge: Edge) => latest.current.onSelectEdge?.(edge),
    [],
  );

  function down(e: ReactPointerEvent<HTMLDivElement>) {
    if (e.button !== 0 || !viewRef.current) return;
    const target = e.target as HTMLElement;
    const port = target.closest<HTMLElement>("[data-out]");
    const from = picture.cards.find((c) => c.id === port?.dataset.out);
    if (from && editable && canStart(from)) {
      setWire({ from, held: true, to: toWorld(e.clientX, e.clientY) });
      gesture.current = {
        x: e.clientX,
        y: e.clientY,
        moved: false,
        view: viewRef.current,
        pan: false,
      };
      stage.current!.setPointerCapture(e.pointerId);
      e.preventDefault();
      return;
    }
    // Cards, edges, labels and tools take their own clicks; only empty
    // space pans or clears the selection.
    if (
      target.closest(
        "button,[data-card],.cv-tools,.cv-hit,.cv-label,a,input,select,textarea",
      )
    )
      return;
    gesture.current = {
      x: e.clientX,
      y: e.clientY,
      moved: false,
      view: viewRef.current,
      pan: true,
    };
    stage.current!.setPointerCapture(e.pointerId);
  }

  function move(e: ReactPointerEvent<HTMLDivElement>) {
    const g = gesture.current;
    if (!g) {
      if (wire && !wire.held)
        setWire({ ...wire, to: toWorld(e.clientX, e.clientY) });
      return;
    }
    const dx = e.clientX - g.x;
    const dy = e.clientY - g.y;
    if (Math.hypot(dx, dy) > 3) g.moved = true;
    if (g.pan) setView({ ...g.view, x: g.view.x + dx, y: g.view.y + dy });
    else if (wire) setWire({ ...wire, to: toWorld(e.clientX, e.clientY) });
  }

  function up(e: ReactPointerEvent<HTMLDivElement>) {
    const g = gesture.current;
    gesture.current = undefined;
    if (!g) return;
    if (g.pan) {
      if (!g.moved) {
        setWire(undefined);
        onClear?.();
      }
      return;
    }
    // A click on a port waits for a click on another card's input.
    if (!g.moved) setWire(wire && { ...wire, held: false });
    else finishWire(cardAt(e.clientX, e.clientY));
  }

  const v = view ?? { x: 0, y: 0, zoom: 1 };
  // A graph wider than the canvas shows which way the rest of it lies.
  const b = picture.bounds;
  const hidden = {
    left: !!view && v.x + b.x * v.zoom < 0,
    right: !!view && v.x + (b.x + b.width) * v.zoom > width,
  };
  const slide = (direction: number) =>
    view && setView({ ...view, x: view.x + direction * width * 0.6 });
  const dragging = (e: React.DragEvent) =>
    !!onDropStep && Array.from(e.dataTransfer.types).includes(STEP_MIME);
  const more = (side: "left" | "right") => (
    <button
      className={"cv-more " + side}
      aria-label={"Show more to the " + side}
      title={"More to the " + side + " · Shift+scroll"}
      disabled={!hidden[side]}
      onClick={() => slide(side === "left" ? 1 : -1)}
    >
      {side === "left" ? <ChevronLeft /> : <ChevronRight />}
    </button>
  );
  const zoomTools = (
    <div className="cv-tools cv-zoom">
      <button
        aria-label="Zoom out"
        title="Zoom out"
        onClick={() => view && zoomAt(view, 1 / 1.2)}
      >
        <Minus />
      </button>
      <button
        className="cv-percent"
        title="Reset zoom"
        onClick={() => view && zoomAt(view, 1 / view.zoom)}
      >
        {Math.round(v.zoom * 100)}%
      </button>
      <button
        aria-label="Zoom in"
        title="Zoom in"
        onClick={() => view && zoomAt(view, 1.2)}
      >
        <Plus />
      </button>
      <span className="cv-divide" />
      <button
        aria-label="Fit graph"
        title="Fit graph"
        onClick={() => {
          const el = stage.current!;
          setView(fitView(picture, el.clientWidth, el.clientHeight - strip));
        }}
      >
        <Maximize />
      </button>
    </div>
  );
  const tools = !floating ? (
    <div className="cv-bar">
      {zoomTools}
      <div className="cv-tools cv-slide">
        {more("left")}
        {more("right")}
      </div>
    </div>
  ) : (
    <>
      {hidden.left && more("left")}
      {hidden.right && more("right")}
      {zoomTools}
    </>
  );
  return (
    <div
      ref={stage}
      className={"cv-stage" + (wire ? " linking" : "") + (run ? " cv-run" : "")}
      style={{
        backgroundPosition: v.x + "px " + v.y + "px",
        backgroundSize: 18 * v.zoom + "px " + 18 * v.zoom + "px",
      }}
      onFocus={(e) => {
        const target = e.target as HTMLElement;
        // Focus scrolls a clipped stage natively; the view pans instead.
        const el = e.currentTarget;
        el.scrollLeft = el.scrollTop = 0;
        // Not focus from a press: a click must land where it was aimed.
        if (pressed.current) return;
        reveal(
          target.closest<HTMLElement>("[data-card]")?.dataset.card ??
            target.closest<HTMLElement>("[data-loop]")?.dataset.loop,
        );
      }}
      onPointerDownCapture={() => (pressed.current = true)}
      onPointerUpCapture={() => (pressed.current = false)}
      onPointerCancelCapture={() => (pressed.current = false)}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onKeyDown={(e) => {
        if (e.key === "Escape") setWire(undefined);
      }}
      onDragOver={(e) => {
        if (!dragging(e)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
      }}
      onDrop={(e) => {
        if (!dragging(e)) return;
        e.preventDefault();
        const kind = e.dataTransfer.getData(STEP_MIME);
        const at = toWorld(e.clientX, e.clientY);
        // Insert after the card under the pointer, or the nearest card above.
        const inside = picture.cards.find(
          (c) =>
            at.x >= c.x &&
            at.x <= c.x + c.width &&
            at.y >= c.y &&
            at.y <= c.y + c.height,
        );
        const above = picture.cards
          .filter((c) => c.y + c.height <= at.y)
          .sort(
            (p, q) =>
              Math.hypot(p.x + p.width / 2 - at.x, p.y + p.height - at.y) -
              Math.hypot(q.x + q.width / 2 - at.x, q.y + q.height - at.y),
          )[0];
        onDropStep!(kind, inside ?? above);
      }}
    >
      {view && (
        <Clip strip={strip}>
          <div
            className="cv-world"
            style={{
              transform: `translate(${v.x}px, ${v.y}px) scale(${v.zoom})`,
            }}
          >
            <Wires
              edges={picture.edges}
              done={run?.done.join()}
              hot={run?.hot.join()}
              taken={run?.taken.join()}
              onSelectEdge={onSelectEdge ? selectEdge : undefined}
            />
            {wire?.to && (
              <svg className="cv-wires" width="1" height="1">
                <path
                  className="cv-route wire"
                  d={`M${wire.from.x + wire.from.width / 2} ${wire.from.y + wire.from.height} L${wire.to.x} ${wire.to.y}`}
                />
              </svg>
            )}
            <Labels edges={picture.edges} />
            {drawn.tags.map((tag) => (
              <TagView
                key={tag.loop}
                tag={tag}
                loop={run?.loops[tag.loop]}
                selected={selected === tag.loop}
                onSelect={selectTag}
              />
            ))}
            {picture.cards.map((card) => (
              <CardView
                key={card.id}
                card={card}
                selected={selected === card.id}
                state={run?.cards[card.id]}
                editable={editable}
                linking={!!wire}
                start={editable && canStart(card)}
                link={
                  !wire
                    ? undefined
                    : wire.from.id === card.id
                      ? "from"
                      : canLink(wire.from, card)
                        ? "to"
                        : undefined
                }
                onSelect={selectCard}
              />
            ))}
          </div>
        </Clip>
      )}
      {children}
      {tools}
    </div>
  );
}

// A Run draws its graph above a strip of tools that no card enters.
function Clip({ strip, children }: { strip: number; children: ReactNode }) {
  return strip ? (
    <div className="cv-clip" style={{ bottom: strip }}>
      {children}
    </div>
  ) : (
    children
  );
}

// The lines, redrawn only when the picture or a line's Run state changes.
// Run state arrives as joined edge IDs, so equal states compare equal.
const Wires = memo(function Wires({
  edges,
  done,
  hot,
  taken,
  onSelectEdge,
}: {
  edges: Edge[];
  done?: string;
  hot?: string;
  taken?: string;
  onSelectEdge?: (edge: Edge) => void;
}) {
  const set = (ids?: string) => new Set(ids ? ids.split(",") : []);
  const finished = set(done);
  const running = set(hot);
  const returned = set(taken);
  return (
    <svg className="cv-wires" width="1" height="1" aria-label="Connections">
      {edges.map((edge) => (
        <g key={edge.id} data-edge={edge.id}>
          {onSelectEdge && edge.kind !== "return" && (
            <path
              className="cv-hit"
              d={edge.path}
              onClick={() => onSelectEdge(edge)}
            />
          )}
          <path
            className={
              "cv-route " +
              edge.kind +
              (finished.has(edge.id) ? " done" : "") +
              (running.has(edge.id) ? " hot" : "") +
              (returned.has(edge.id) ? " taken" : "")
            }
            d={edge.path}
          />
        </g>
      ))}
    </svg>
  );
});

const Labels = memo(function Labels({ edges }: { edges: Edge[] }) {
  return edges.map(
    (edge) =>
      edge.label && (
        <span
          key={edge.id}
          className={"cv-label " + edge.label.tone}
          style={{
            left: edge.label.x,
            top: edge.label.y,
            width: edge.label.width,
            height: edge.label.height,
          }}
        >
          {edge.label.text}
        </span>
      ),
  );
});

const TagView = memo(
  function TagView({
    tag,
    loop,
    selected,
    onSelect,
  }: {
    tag: Tag;
    loop?: LoopRun;
    selected: boolean;
    onSelect: (loop: string) => void;
  }) {
    const text = loop?.text ?? tag.text;
    return (
      <button
        className="cv-tag"
        aria-pressed={selected}
        data-loop={tag.loop}
        data-paused={loop?.paused || undefined}
        title={
          !loop
            ? "Loop settings"
            : loop.paused
              ? "Paused at its limit · Select to extend or pick a pass"
              : loop.passes
                ? "Pass " + loop.pass + " of " + loop.passes + " · Pick a pass"
                : "No pass yet"
        }
        style={{
          left: tag.x,
          top: tag.y,
          width: loop?.width ?? tag.width,
          height: tag.height,
        }}
        onClick={() => onSelect(tag.loop)}
      >
        <Return />
        {text}
      </button>
    );
  },
  (a, b) =>
    a.tag === b.tag &&
    a.selected === b.selected &&
    a.onSelect === b.onSelect &&
    a.loop?.text === b.loop?.text &&
    a.loop?.width === b.loop?.width &&
    a.loop?.paused === b.loop?.paused &&
    a.loop?.pass === b.loop?.pass &&
    a.loop?.passes === b.loop?.passes,
);

function markOf(card: Card, state: CardRun) {
  if (card.role === "reviewer") return undefined;
  if (state.verdict === "requestChanges") return "returned";
  return state.status;
}

const CardView = memo(
  function CardView({
    card,
    selected,
    state,
    editable,
    linking,
    start: startable,
    link,
    onSelect,
  }: {
    card: Card;
    selected: boolean;
    state?: CardRun;
    editable: boolean;
    linking: boolean;
    start: boolean;
    link?: "from" | "to";
    onSelect: (card: Card) => void;
  }) {
    if (renders) renders.cards++;
    const start = card.role === "start";
    const subtitle = state ? state.note : card.subtitle;
    const mark = state && markOf(card, state);
    return (
      <div
        className={"cv-card" + (card.stacked ? " stacked" : "")}
        data-card={card.id}
        data-role={card.role}
        data-icon={card.icon}
        data-state={state?.status}
        data-verdict={state?.verdict}
        data-link={link}
        data-clipped={card.clipped || undefined}
        aria-current={selected}
        style={{
          left: card.x,
          top: card.y,
          width: card.width,
          height: card.height,
        }}
      >
        <button
          className="cv-body"
          aria-pressed={selected}
          aria-describedby={card.clipped ? "full-" + card.id : undefined}
          onClick={() => onSelect(card)}
        >
          {start ? <Glyph icon="start" size={16} /> : <Tile icon={card.icon} />}
          {/* The button is named by what it shows. Spaces keep words apart. */}
          <span
            className="cv-copy"
            title={
              card.clipped || state
                ? card.title + (subtitle ? "\n" + subtitle : "")
                : undefined
            }
          >
            <b>{card.title}</b> {subtitle && <small>{subtitle}</small>}
          </span>{" "}
          {card.approval && (
            <span className="cv-approval" title="Asks for human approval">
              <ShieldCheck role="img" aria-label="Approval required" />
            </span>
          )}{" "}
          {mark && (
            <StatusMark
              mark={mark}
              // A returned verdict reads in the note.
              label={mark === "returned" ? undefined : unsaid(state)}
            />
          )}
        </button>
        {card.clipped && (
          // A name past the width cap reads in full on hover and focus.
          <span className="cv-full" id={"full-" + card.id} role="tooltip">
            <b>{card.title}</b>
            {subtitle && <small>{subtitle}</small>}
          </span>
        )}
        {!start && (
          <button
            className="cv-port in"
            tabIndex={editable ? 0 : -1}
            disabled={!editable}
            data-in={card.id}
            aria-label={"Connect to " + card.id}
            onClick={linking ? () => onSelect(card) : undefined}
          />
        )}
        <button
          className="cv-port out"
          tabIndex={startable ? 0 : -1}
          disabled={!startable}
          data-out={card.id}
          aria-label={"Connect from " + card.id}
        />
        {card.side && <span className="cv-port side" />}
      </div>
    );
  },
  (a, b) =>
    a.card === b.card &&
    a.selected === b.selected &&
    a.editable === b.editable &&
    a.linking === b.linking &&
    a.start === b.start &&
    a.link === b.link &&
    a.onSelect === b.onSelect &&
    a.state?.status === b.state?.status &&
    a.state?.note === b.state?.note &&
    a.state?.verdict === b.state?.verdict,
);
