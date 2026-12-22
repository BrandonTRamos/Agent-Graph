// WebDriver script. Lists what a low-vision reader would struggle with on the
// page as drawn: text below 13px, text below WCAG AA contrast, inputs and
// bordered buttons below 3:1 against their surroundings, and motion when the
// system asks for none. Entries name an element, never page text.
const MINIMUM = 13;
const paint = document.createElement("canvas").getContext("2d", {
  willReadFrequently: true,
});
// Any CSS color as [red, green, blue, alpha].
function rgba(color) {
  paint.clearRect(0, 0, 1, 1);
  paint.fillStyle = color;
  paint.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = paint.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a / 255];
}
const over = (top, under) =>
  [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1);
function luminance(color) {
  const [r, g, b] = color.map((c) =>
    c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}
// The backgrounds an element may show: one color, or each end of a gradient.
// Dotted grids are decoration, so their radial gradients do not count.
function backgrounds(element) {
  if (!element)
    return [
      rgba(
        getComputedStyle(document.documentElement).colorScheme === "dark"
          ? "black"
          : "white",
      ),
    ];
  const style = getComputedStyle(element);
  const stops = style.backgroundImage.startsWith("linear-gradient")
    ? style.backgroundImage.match(/(?:rgba?|color)\([^)]*\)/g).map(rgba)
    : [rgba(style.backgroundColor)];
  if (stops.every((c) => c[3] === 1)) return stops;
  const under = backgrounds(element.parentElement);
  return stops.flatMap((c) => under.map((u) => over(c, u)));
}
const fades = (element) =>
  element
    ? Number(getComputedStyle(element).opacity) * fades(element.parentElement)
    : 1;
const least = (color, surfaces, opacity) =>
  Math.min(
    ...surfaces.map((s) =>
      contrast(over([color[0], color[1], color[2], color[3] * opacity], s), s),
    ),
  );
const visible = (e) =>
  e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const name = (e) =>
  e.tagName.toLowerCase() +
  (typeof e.className === "string" && e.className
    ? "." + e.className.trim().replace(/\s+/g, ".")
    : "");
const path = (e) =>
  (e.parentElement ? name(e.parentElement) + ">" : "") + name(e);
// How well a full outline stands out from what surrounds it. A single side,
// such as a tab's underline or the rule between two rows, outlines nothing.
function outline(element) {
  const style = getComputedStyle(element);
  const colors = ["Top", "Right", "Bottom", "Left"]
    .filter(
      (side) =>
        style[`border${side}Style`] !== "none" &&
        parseFloat(style[`border${side}Width`]) > 0,
    )
    .map((side) => rgba(style[`border${side}Color`]))
    .filter((color) => color[3]);
  if (colors.length < 4) return undefined;
  const outside = backgrounds(element.parentElement);
  return Math.min(...colors.map((c) => least(c, outside, fades(element))));
}

const problems = new Set();
const fields =
  "input:not([type=checkbox]):not([type=radio]):not([type=range]),select,textarea";
for (const element of document.body.querySelectorAll("*")) {
  if (!visible(element) || element.closest("svg")) continue;
  const style = getComputedStyle(element);
  const field = element.matches(fields);
  const reads =
    field ||
    [...element.childNodes].some(
      (n) => n.nodeType === Node.TEXT_NODE && n.textContent.trim(),
    );
  // WCAG exempts disabled controls from contrast, not from size.
  const disabled = !!element.closest(":disabled");
  if (reads && element.tagName !== "OPTION") {
    const size = parseFloat(style.fontSize);
    if (size < MINIMUM) problems.add(`text ${size}px ${path(element)}`);
    const needed =
      size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700)
        ? 3
        : 4.5;
    const found = least(
      rgba(style.color),
      backgrounds(element),
      fades(element),
    );
    if (!disabled && found < needed)
      problems.add(`text contrast ${found.toFixed(2)} ${path(element)}`);
  }
  if (disabled) continue;
  // A borderless button is known by its text or icon. A field needs an
  // outline: its own, or that of the box around it.
  const found =
    outline(element) ?? (field ? (outline(element.parentElement) ?? 0) : 3);
  if ((field || element.matches("button")) && found < 3)
    problems.add(`control contrast ${found.toFixed(2)} ${path(element)}`);
}
if (matchMedia("(prefers-reduced-motion: reduce)").matches)
  for (const animation of document.getAnimations())
    problems.add("motion " + path(animation.effect.target));
return [...problems].sort();
