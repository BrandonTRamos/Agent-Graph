import { iconOf, type Icon } from "../canvas/presentation";
import { Return, Tile } from "../canvas/icons";
import type { Step } from "./definition";

// The library's Step kinds, drawn with the canvas icons.
export const libraryIcons: Record<string, Icon | "loop"> = {
  Agent: "codex",
  Command: "command",
  GitHub: "github",
  Review: "decision",
  Loop: "loop",
  Wait: "wait",
  TypeScript: "script",
  Data: "data",
};

export function KindSymbol({ kind }: { kind: Icon | "loop" }) {
  if (kind === "loop")
    return (
      <span className="cv-icon ed-loop-icon">
        <Return size={16} />
      </span>
    );
  return <Tile icon={kind} size={16} />;
}

export function StepSymbol({ step }: { step: Step }) {
  return <KindSymbol kind={step.loop ? "loop" : iconOf(step)} />;
}
