import {
  Bot,
  Braces,
  FileCode2,
  GitFork,
  Rocket,
  Timer,
  type LucideIcon,
} from "lucide-react";
import type { Icon } from "./presentation";

// Drawn paths from the editor mockup, on a 24-unit grid.
const drawn: Partial<Record<Icon, string>> = {
  codex: "M8 5l-6 7 6 7 M16 5l6 7-6 7 M13 5l-2 14",
  claude:
    "M12 2v20M2 12h20M5 5l14 14M19 5 5 19M8 3l8 18M3 16l18-8M16 3 8 21M3 8l18 8",
  agy: "M12 2Q13 11 22 12Q13 13 12 22Q11 13 2 12Q11 11 12 2Z",
  start: "M14 2 4 14h7l-1 8 10-13h-7z",
  command: "M4 6l6 6-6 6M12 18h8",
  decision:
    "M10.5 3a2 2 0 0 1 3 0L21 10.5a2 2 0 0 1 0 3L13.5 21a2 2 0 0 1-3 0L3 13.5a2 2 0 0 1 0-3z M8 12l3 3 5-6",
  github:
    "M5 8v8 M8 5a3 3 0 1 1-6 0 3 3 0 0 1 6 0 M8 19a3 3 0 1 1-6 0 3 3 0 0 1 6 0 M13 5h3q3 0 3 3v8 M15 2l-3 3 3 3 M22 19a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
};

const lucide: Partial<Record<Icon, LucideIcon>> = {
  agent: Bot,
  script: FileCode2,
  deploy: Rocket,
  wait: Timer,
  data: Braces,
  parallel: GitFork,
};

export const iconColors: Record<Icon, string> = {
  start: "var(--cv-mint)",
  codex: "var(--cv-violet)",
  agent: "var(--cv-violet)",
  claude: "#ffac7e",
  agy: "#82d4ff",
  command: "var(--cv-blue)",
  script: "var(--cv-blue)",
  wait: "var(--cv-blue)",
  github: "#c0baff",
  decision: "var(--cv-amber)",
  deploy: "#ff99b7",
  data: "var(--cv-sub)",
  parallel: "var(--cv-violet)",
};

export function Glyph({ icon, size = 18 }: { icon: Icon; size?: number }) {
  const path = drawn[icon];
  if (path)
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.8}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d={path} />
      </svg>
    );
  const Drawn = lucide[icon] ?? Braces;
  return <Drawn width={size} height={size} strokeWidth={1.8} />;
}

// A square tile with the icon on a tint of its color.
export function Tile({ icon, size = 18 }: { icon: Icon; size?: number }) {
  return (
    <span
      className="cv-icon"
      style={{ "--cv-color": iconColors[icon] } as React.CSSProperties}
    >
      <Glyph icon={icon} size={size} />
    </span>
  );
}

export function Return({ size = 12 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M4 5v6h6 M4 11a8 8 0 1 1 1 6" />
    </svg>
  );
}

// Run status marks, drawn like docs/design/step-inspector.html. Each status
// has its own shape, so none is told by color alone.
export const marks: Record<string, string> = {
  succeeded: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M8 12l3 3 5-6",
  running: "M12 3a9 9 0 1 1-9 9 M3.6 9l.3-.8 M6 5.5l.6-.5 M12 8v4l3 2",
  waiting: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0",
  failed: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M9 9l6 6 M15 9l-6 6",
  cancelled: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M5.6 5.6l12.8 12.8",
  skipped: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M8 12h8",
  restricted: "M6 11h12v9H6z M8 11V8a4 4 0 0 1 8 0v3",
  paused: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M10 9v6 M14 9v6",
  returned: "M4 5v6h6 M4 11a8 8 0 1 1 1 6",
};

// Named only where no text beside it tells the status.
export function StatusMark({ mark, label }: { mark: string; label?: string }) {
  return (
    <svg
      className="cv-mark"
      data-mark={mark}
      width={17}
      height={17}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      role={label && "img"}
      aria-label={label}
      aria-hidden={!label}
    >
      <path d={marks[mark] ?? marks.waiting} />
    </svg>
  );
}
