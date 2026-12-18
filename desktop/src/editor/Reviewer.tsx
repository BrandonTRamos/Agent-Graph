import { ChevronDown, Lock, MessageSquare, Trash2 } from "lucide-react";
import { KindSymbol } from "./symbols";
import type { Icon } from "../canvas/presentation";
import type { Step } from "./definition";

export const strategyNames: Record<string, string> = {
  unanimous: "Unanimous",
  specialized: "Specialized",
  sequential: "Sequential",
  adjudicated: "Adjudicated",
  sequentialAdjudicated: "Sequential adjudicated",
};

import { providers, reviewerCount } from "./reviewers";

const efforts = ["low", "medium", "high", "xhigh"];

export function reviewerIcon(provider: string): Icon {
  return provider === "codex" || provider === "claude" || provider === "agy"
    ? provider
    : "agent";
}

type Reviewer = Record<string, unknown>;

// One reviewer of a Review Step, laid out like the mockup's agent settings.
export function ReviewerInspector({
  step,
  index,
  update,
  remove,
}: {
  step: Step;
  index: number;
  update: (patch: Partial<Step>) => void;
  // Absent while the rule needs every reviewer.
  remove?: () => void;
}) {
  const review = step.review!;
  const reviewers = review.reviewers as unknown[];
  const count = reviewerCount(review.strategy);
  const reviewer = (reviewers[index] ?? {}) as Reviewer;
  const text = (key: string) =>
    typeof reviewer[key] === "string" ? (reviewer[key] as string) : "";
  const change = (patch: Reviewer) =>
    update({
      review: {
        ...review,
        reviewers: reviewers.map((r, i) =>
          i === index ? { ...reviewer, ...patch } : r,
        ),
      },
    });
  const provider = text("provider");
  const effort = text("effort");
  return (
    <>
      <div className="ed-row">
        <KindSymbol kind={reviewerIcon(provider)} />
        <div>
          <b>Reviewer</b>
          <small className="ed-mono">
            {step.id} · {text("id") || index + 1}
          </small>
        </div>
        {remove && (
          <button
            aria-label="Remove reviewer"
            title="Remove reviewer"
            onClick={remove}
          >
            <Trash2 />
          </button>
        )}
      </div>
      {!remove && (
        <small>
          {strategyNames[review.strategy] ?? review.strategy} needs {count}{" "}
          reviewers
          {count === 3 ? "; the third adjudicates" : ""}. Change the decision
          rule on the decision card to change how many.
        </small>
      )}
      <div className="ed-tabs">
        <button aria-pressed="true">Setup</button>
      </div>
      <label>
        Reviewer ID
        <input
          name="reviewerId"
          value={text("id")}
          onChange={(e) => change({ id: e.target.value })}
        />
      </label>
      <label>
        Provider
        <span className="ed-select">
          <KindSymbol kind={reviewerIcon(provider)} />
          <select
            name="reviewerProvider"
            value={provider}
            onChange={(e) => change({ provider: e.target.value, model: "" })}
          >
            {!providers.some(([id]) => id === provider) && (
              <option value={provider}>{provider || "Choose"}</option>
            )}
            {providers.map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
          <ChevronDown />
        </span>
      </label>
      <div className="ed-dual">
        <label>
          Model
          <input
            name="reviewerModel"
            placeholder="Model ID"
            value={text("model")}
            onChange={(e) => change({ model: e.target.value })}
          />
        </label>
        <label>
          Effort
          <select
            name="reviewerEffort"
            value={effort}
            onChange={(e) => change({ effort: e.target.value })}
          >
            {!efforts.includes(effort) && (
              <option value={effort}>{effort || "Choose"}</option>
            )}
            {efforts.map((value) => (
              <option key={value} value={value}>
                {value.charAt(0).toUpperCase() + value.slice(1)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <label>
        Focus
        <textarea
          name="reviewerArea"
          rows={6}
          className="ed-prompt"
          placeholder="What should this reviewer check?"
          value={text("area")}
          onChange={(e) => change({ area: e.target.value })}
        />
      </label>
      <label>
        Session
        <span className="ed-select">
          <MessageSquare />
          <select disabled value="fresh">
            <option value="fresh">Fresh session</option>
          </select>
        </span>
      </label>
      <label>
        Execution profile
        <span className="ed-select">
          <Lock />
          <select disabled value="readOnly">
            <option value="readOnly">Read-only</option>
          </select>
        </span>
      </label>
    </>
  );
}
