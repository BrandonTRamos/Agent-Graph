import { History } from "lucide-react";
import { Time } from "./presentation";
import type { Activity } from "./service";

export function Modes({
  edit,
  replaying,
  available,
  seek,
}: {
  edit?: () => void;
  replaying: boolean;
  available: number;
  seek: (index?: number) => void;
}) {
  return (
    <div className="modes">
      {edit && (
        <button
          aria-label="Edit"
          title="Edit the latest Workflow file"
          onClick={edit}
        >
          Edit
        </button>
      )}
      <button aria-pressed={!replaying} onClick={() => seek()}>
        <i />
        Live
      </button>
      <button
        aria-label="Replay"
        aria-pressed={replaying}
        disabled={!available}
        onClick={() => {
          if (!replaying) seek(available - 1);
        }}
      >
        <History />
        Replay
      </button>
    </div>
  );
}

export function Scrubber({
  event,
  index,
  count,
  seek,
}: {
  event: Activity;
  index: number;
  count: number;
  seek: (index: number) => void;
}) {
  return (
    <div className="scrubber">
      <Time at={event.at} />
      <button
        aria-label="Previous event"
        disabled={!index}
        onClick={() => seek(index - 1)}
      >
        ◀
      </button>
      <input
        type="range"
        aria-label="Replay to event"
        min={0}
        max={count - 1}
        value={index}
        onChange={(e) => seek(e.currentTarget.valueAsNumber)}
      />
      <button
        aria-label="Next event"
        disabled={index === count - 1}
        onClick={() => seek(index + 1)}
      >
        ▶
      </button>
      {index + 1} / {count}
    </div>
  );
}
