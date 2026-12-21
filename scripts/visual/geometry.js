// WebDriver script. Return only bounded diagnostic codes, never page text.
const [name] = arguments;
const all = (selector) => [...document.querySelectorAll(selector)];
const errors = new Set(),
  checks = [];
const check = (ok, code) => {
  checks.push(code);
  if (!ok) errors.add(code);
};
const visible = (e) =>
  e?.checkVisibility({ opacityProperty: true, visibilityProperty: true });
function targetSpace(button, rect) {
  if (rect.width >= 24 && rect.height >= 24) return true;
  // Compact Replay arrows rely on the scrubber's padding and gap. Require
  // a 24px square centered on the glyph clear of every other target.
  if (!button.closest(".scrubber")) return false;
  const x = rect.x + rect.width / 2,
    y = rect.y + rect.height / 2;
  const bar = button.parentElement.getBoundingClientRect();
  return (
    rect.width >= 8 &&
    rect.height >= 12 &&
    y - 12 >= bar.top &&
    y + 12 <= bar.bottom &&
    all(".scrubber button,.scrubber input").every((other) => {
      if (other === button) return true;
      const r = other.getBoundingClientRect();
      return r.right <= x - 12 || r.left >= x + 12;
    })
  );
}
function control(button, label) {
  if (
    !button?.matches("button:enabled") ||
    !visible(button) ||
    button.tabIndex < 0 ||
    button.closest("[inert],[aria-hidden=true],[aria-disabled=true]") ||
    (button.getAttribute("aria-label") ?? button.innerText.trim()) !== label
  )
    return false;
  const r = button.getBoundingClientRect();
  return (
    targetSpace(button, r) &&
    button.scrollWidth <= button.clientWidth &&
    button.scrollHeight <= button.clientHeight &&
    [0.1, 0.5, 0.9].every((x) =>
      [0.2, 0.5, 0.8].every((y) =>
        button.contains(
          document.elementFromPoint(r.x + x * r.width, r.y + y * r.height),
        ),
      ),
    )
  );
}
const light = ["reviews", "gate"].includes(name);
check(
  getComputedStyle(document.documentElement).colorScheme ===
    (light ? "light" : "dark"),
  "theme",
);
const cards = all("[data-card]");
const routes = all("[data-edge] .cv-route");
const [count, edges] = {
  edit: [7, 8],
  large: [501, 500],
  gate: [2, 1],
  reviews: [2, 1],
  failure: [3, 2],
  replay: [3, 2],
}[name];
check(cards.length === count, "cards");
check(routes.length === edges, "edges");
const boxes = cards.map((e) => e.getBoundingClientRect());
check(
  boxes.every(
    (a, i) =>
      a.width > 0 &&
      a.height > 0 &&
      boxes
        .slice(0, i)
        .every(
          (b) =>
            a.right <= b.left ||
            b.right <= a.left ||
            a.bottom <= b.top ||
            b.bottom <= a.top,
        ),
  ),
  "overlap",
);
check(
  routes.every(
    (p) =>
      visible(p) &&
      p.getTotalLength() > 0 &&
      getComputedStyle(p).stroke !== "none",
  ),
  "connections",
);
function reasonFits() {
  const input = document.querySelector('.approval input[name="decisionReason"]');
  const label = input?.labels?.[0];
  if (!visible(label) || !visible(input) || label.textContent.trim() !== "Reason (required)")
    return false;
  const range = document.createRange();
  range.selectNodeContents(label);
  const lines = [...range.getClientRects()].filter((r) => r.width > 0);
  const box = label.getBoundingClientRect();
  return (
    lines.length === 1 &&
    lines[0].left >= box.left &&
    lines[0].right <= input.getBoundingClientRect().left &&
    label.scrollWidth <= label.clientWidth
  );
}
check(
  (name !== "gate" || reasonFits()) &&
  all(".cv-card:not([data-clipped]) .cv-copy b, .cv-label, .cv-tag").every(
    (e) =>
      visible(e) &&
      e.scrollWidth <= e.clientWidth &&
      e.scrollHeight <= e.clientHeight,
  ),
  "labels",
);
check(
  cards.every((c) => {
    const b = c.querySelector("button.cv-body:enabled");
    return (
      visible(b) &&
      b.tabIndex >= 0 &&
      b.innerText.trim() &&
      !b.closest("[inert],[aria-hidden=true]")
    );
  }),
  "controls",
);
if (name === "edit") {
  const rail = document.querySelector(".cv-route.return");
  check(
    visible(rail) &&
      Math.abs(rail.getBoundingClientRect().left - 614.1) < 0.5 &&
      getComputedStyle(rail).transform === "none",
    "rail",
  );
}
if (name === "large") {
  const card = document.querySelector("[data-clipped]");
  const button = card?.querySelector(".cv-body");
  check(
    button?.querySelector("b").textContent ===
      "Verify concurrent requests across independent workspaces" &&
      document
        .getElementById(button.getAttribute("aria-describedby"))
        ?.textContent.includes("independent workspaces"),
    "description",
  );
}
if (name === "gate") {
  const button = document.querySelector(".approval .primary");
  check(
    control(button, "Approve and continue") &&
      control(document.querySelector(".approval .cancel"), "Reject and stop"),
    "approval",
  );
  const style = button && getComputedStyle(button);
  check(
    button?.matches(":focus-visible") &&
      parseFloat(style.outlineWidth) >= 2 &&
      style.outlineStyle !== "none" &&
      style.outlineColor !== "rgba(0, 0, 0, 0)",
    "focus",
  );
}
if (name === "reviews") {
  const reviewers = all(".review-card");
  check(
    reviewers.length === 2 &&
      ["Codex", "Claude Code"].every(
        (id, i) =>
          control(reviewers[i], reviewers[i].innerText.trim()) &&
          reviewers[i].innerText.startsWith(id) &&
          reviewers[i].innerText.includes(
            ["Tracing the export key", "Auditing concurrent requests"][i],
          ),
      ),
    "reviewers",
  );
}
if (name === "failure") {
  check(
    [
      "tests/export.test.ts:42",
      "Received 2",
      "Concurrent requests failed",
    ].every((t) => document.body.innerText.includes(t)),
    "failure",
  );
}
if (name === "replay") {
  check(
    !document.body.innerText.includes("Received 2") &&
      control(
        document.querySelector("button[aria-label='Next event']"),
        "Next event",
      ),
    "replay",
  );
}
return { checks, errors: [...errors] };
