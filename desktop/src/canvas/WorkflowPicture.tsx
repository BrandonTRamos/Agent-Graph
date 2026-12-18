import {
  useEffect,
  useLayoutEffect,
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
import { Glyph, Return, Tile } from "./icons";
import type { Card, Edge, Picture, Point } from "./presentation";
import { fitView, initialView, MAX_ZOOM, MIN_ZOOM, type View } from "./view";
import "./canvas.css";

export const STEP_MIME = "application/x-agent-graph-step";

interface Props {
  picture: Picture;
  // A card ID, or a Loop ID for its tag.
  selected?: string;
  // Run state per card ID, drawn as data-state.
  states?: Record<string, string>;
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

export function WorkflowPicture({
  picture,
  selected,
  states,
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
  const stage = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<View>();
  const [width, setWidth] = useState(0);
  const viewRef = useRef(view);
  viewRef.current = view;
  const [wire, setWire] = useState<{ from: Card; to?: Point; held: boolean }>();
  const gesture = useRef<{
    x: number;
    y: number;
    moved: boolean;
    view: View;
    pan: boolean;
  }>(undefined);

  useLayoutEffect(() => {
    const el = stage.current!;
    const measure = () => {
      setWidth(el.clientWidth);
      if (viewRef.current || !el.clientWidth || !el.clientHeight) return;
      setView(initialView(picture, el.clientWidth, el.clientHeight));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
    // Keep the reader's viewport while the draft changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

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

  function finishWire(target?: Card) {
    if (wire && target && target.role !== "start" && target.id !== wire.from.id)
      onConnect?.(wire.from, target);
    setWire(undefined);
  }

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
  return (
    <div
      ref={stage}
      className={"cv-stage" + (wire ? " linking" : "")}
      style={{
        backgroundPosition: v.x + "px " + v.y + "px",
        backgroundSize: 18 * v.zoom + "px " + 18 * v.zoom + "px",
      }}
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
        <div
          className="cv-world"
          style={{
            transform: `translate(${v.x}px, ${v.y}px) scale(${v.zoom})`,
          }}
        >
          <svg
            className="cv-wires"
            width="1"
            height="1"
            aria-label="Connections"
          >
            {picture.edges.map((edge) => (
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
                    (states?.[edge.to] === "running" &&
                    states?.[edge.from] === "succeeded"
                      ? " hot"
                      : "")
                  }
                  d={edge.path}
                />
              </g>
            ))}
            {wire?.to && (
              <path
                className="cv-route wire"
                d={`M${wire.from.x + wire.from.width / 2} ${wire.from.y + wire.from.height} L${wire.to.x} ${wire.to.y}`}
              />
            )}
          </svg>
          {picture.edges.map(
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
          )}
          {picture.tags.map((tag) => (
            <button
              key={tag.loop}
              className="cv-tag"
              aria-pressed={selected === tag.loop}
              aria-label={"Loop " + tag.loop}
              title="Loop settings"
              style={{
                left: tag.x,
                top: tag.y,
                width: tag.width,
                height: tag.height,
              }}
              onClick={() => onSelectTag?.(tag.loop)}
            >
              <Return />
              {tag.text}
            </button>
          ))}
          {picture.cards.map((card) => (
            <CardView
              key={card.id}
              card={card}
              selected={selected === card.id}
              state={states?.[card.id]}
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
              onSelect={() => {
                if (wire && !wire.held) return finishWire(card);
                onSelectCard?.(card);
              }}
            />
          ))}
        </div>
      )}
      {children}
      {hidden.left && (
        <button
          className="cv-more left"
          aria-label="Show more to the left"
          title="More to the left · Shift+scroll"
          onClick={() => slide(1)}
        >
          <ChevronLeft />
        </button>
      )}
      {hidden.right && (
        <button
          className="cv-more right"
          aria-label="Show more to the right"
          title="More to the right · Shift+scroll"
          onClick={() => slide(-1)}
        >
          <ChevronRight />
        </button>
      )}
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
            setView(fitView(picture, el.clientWidth, el.clientHeight));
          }}
        >
          <Maximize />
        </button>
      </div>
    </div>
  );
}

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
  state?: string;
  editable: boolean;
  linking: boolean;
  start: boolean;
  link?: "from" | "to";
  onSelect: () => void;
}) {
  const start = card.role === "start";
  return (
    <div
      className={"cv-card" + (card.stacked ? " stacked" : "")}
      data-card={card.id}
      data-role={card.role}
      data-icon={card.icon}
      data-state={state}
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
        aria-label={
          (card.role === "reviewer" ? "Reviewer " : "Step ") +
          (start ? "start" : card.id)
        }
        aria-pressed={selected}
        aria-describedby={card.clipped ? "full-" + card.id : undefined}
        title={
          card.clipped
            ? card.title + (card.subtitle ? "\n" + card.subtitle : "")
            : undefined
        }
        onClick={onSelect}
      >
        {start ? <Glyph icon="start" size={16} /> : <Tile icon={card.icon} />}
        <span className="cv-copy">
          <b>{card.title}</b>
          {card.subtitle && <small>{card.subtitle}</small>}
        </span>
        {card.approval && (
          <span className="cv-approval" title="Asks for human approval">
            <ShieldCheck aria-label="Approval required" />
          </span>
        )}
      </button>
      {card.clipped && (
        // A name past the width cap reads in full on hover and focus.
        <span className="cv-full" id={"full-" + card.id} role="tooltip">
          <b>{card.title}</b>
          {card.subtitle && <small>{card.subtitle}</small>}
        </span>
      )}
      {!start && (
        <button
          className="cv-port in"
          tabIndex={editable ? 0 : -1}
          disabled={!editable}
          data-in={card.id}
          aria-label={"Connect to " + card.id}
          onClick={linking ? onSelect : undefined}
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
}
