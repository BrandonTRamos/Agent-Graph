// The service must authorize and redact before sending. Also honor visibility
// markers on individual evidence values and mask common credential formats.
export interface Visibility {
  visibility?: "public" | "restricted";
  sensitive?: boolean;
}

export function restricted(value: Visibility) {
  return value.sensitive || value.visibility === "restricted";
}

export function redact(value: string) {
  return value
    .replace(/\b(Bearer|Basic)\s+[^\s"',]+/gi, "$1 [Redacted]")
    .replace(
      /\b(token|password|secret|api[_-]?key|authorization)(["']?\s*[:=]\s*["']?)[^\s"',]+/gi,
      "$1$2[Redacted]",
    );
}

export function evidence(data: unknown) {
  if (data === undefined) return "Unavailable";
  if (data === "") return "Empty string";
  if (typeof data === "string") return redact(data);
  if (data && typeof data === "object" && Object.keys(data).length === 0)
    return Array.isArray(data) ? "Empty list" : "Empty object";
  return JSON.stringify(
    data,
    (key, value) => {
      if (
        /password|secret|token|api[_-]?key|authorization|credential/i.test(key)
      )
        return "[Redacted]";
      if (value && typeof value === "object" && restricted(value))
        return "[Redacted]";
      return typeof value === "string" ? redact(value) : value;
    },
    2,
  );
}
