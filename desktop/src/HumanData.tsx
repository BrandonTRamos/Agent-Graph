import { useState } from "react";
import { evidence, hidden, redact } from "./evidence";

export function humanize(value: string) {
  const words = redact(value)
    .trim()
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

const tones = new Map([
  ["passed", "positive"],
  ["succeeded", "positive"],
  ["approve", "positive"],
  ["failed", "negative"],
  ["requestChanges", "negative"],
  ["running", "pending"],
]);

// Only walk the sanitized tree. Splitting the original object into fields
// before applying evidence() would lose key-based and ancestor restrictions.
function Value({ value }: { value: unknown }) {
  if (value == null) return <span className="muted-value">None</span>;
  if (typeof value === "boolean")
    return <span className="value-tag">{String(value)}</span>;
  if (typeof value === "string") {
    if (!value) return <span className="muted-value">Empty string</span>;
    if (value.length > 240 || value.includes("\n")) return <pre>{value}</pre>;
    if (/^[a-f0-9]{40}(?:[a-f0-9]{24})?$/i.test(value))
      return <code title={value}>{value.slice(0, 8)}</code>;
    if (value.startsWith("https://"))
      return <code className="data-url">{value}</code>;
    if (tones.has(value))
      return (
        <span className={"value-tag " + tones.get(value)}>
          {humanize(value)}
        </span>
      );
    return <span className="data-text">{value}</span>;
  }
  if (Array.isArray(value))
    return value.length ? (
      <ul className="data-items">
        {value.map((item, i) => (
          <li key={i}>
            <Value value={item} />
          </li>
        ))}
      </ul>
    ) : (
      <span className="muted-value">Empty list</span>
    );
  if (typeof value === "object") {
    const entries = Object.entries(value);
    if (!entries.length)
      return <span className="muted-value">Empty object</span>;
    return (
      <dl className="data-grid">
        {entries.map(([key, item]) => (
          <div key={key}>
            <dt title={redact(key)}>{humanize(key)}</dt>
            <dd>
              <Value value={item} />
            </dd>
          </div>
        ))}
      </dl>
    );
  }
  return <span>{String(value)}</span>;
}

const sanitized = (value: unknown): unknown =>
  JSON.parse(evidence({ value })).value;

export function RawData({ value }: { value: unknown }) {
  const [expanded, toggle] = useState(false);
  return (
    <>
      <button
        className="raw-toggle"
        aria-expanded={expanded}
        onClick={() => toggle(!expanded)}
      >
        Raw JSON
      </button>
      {expanded && <pre>{JSON.stringify(sanitized(value), null, 2)}</pre>}
    </>
  );
}

export function HumanData({
  value,
  label,
}: {
  value: unknown;
  label?: string;
}) {
  const structured =
    value != null && typeof value === "object" && !hidden(value);
  const safe: unknown = hidden(value)
    ? "[Redacted]"
    : structured
      ? sanitized(value)
      : typeof value === "string"
        ? redact(value)
        : value;
  return (
    <div className="human-data">
      {label && <h3>{redact(label)}</h3>}
      <Value value={safe} />
      {structured && <RawData value={value} />}
    </div>
  );
}
