"""Keyboard checks shared by the installed journeys."""
from desktop_driver import END, HOME, LEFT, RIGHT, TAB

SELECTED = """
    const list = document.querySelector(arguments[0] + ' [role=tablist]');
    const tabs = [...list.children];
    const tab = tabs.find((t) => t.getAttribute('aria-selected') === 'true');
"""


def exercise_tabs(app, scope, names):
    """Every key of the standard tab pattern. Ends on the first tab."""
    assert app.evaluate(SELECTED + """
        tab.focus();
        return list.ariaLabel && tabs.every((t) => t.role === 'tab') && tabs.map((t) => t.innerText);
    """, scope) == names
    last = len(names) - 1
    for key, index in [(HOME, 0), (LEFT, last), (RIGHT, 0), (RIGHT, 1), (LEFT, 0), (END, last), (HOME, 0)]:
        app.key(key)
        # The focused tab is the only selected tab, the only one in the Tab
        # order and the name of the visible panel it controls.
        state = app.evaluate(SELECTED + """
            const panel = document.getElementById(tab.getAttribute('aria-controls'));
            return [tab.innerText, tab === document.activeElement,
                tabs.filter((t) => t.tabIndex === 0 || t.ariaSelected === 'true').length,
                panel.role, !!panel.getClientRects().length,
                panel.getAttribute('aria-labelledby') === tab.id];
        """, scope)
        assert state == [names[index], True, 1, "tabpanel", True, True], (key, state)
    app.key(TAB)
    assert app.evaluate(SELECTED + "return !list.contains(document.activeElement)", scope), "Tab stays in the tabs"
    app.evaluate(SELECTED + "tab.focus()", scope)


def walk_focus(app):
    """Tab through the page. Every stop shows its focus and is large enough."""
    app.evaluate("window.__stops = new Set()")
    for _ in range(200):
        app.key(TAB)
        stop = app.evaluate("""
            const e = document.activeElement;
            if (e === document.body) return {};
            if (window.__stops.has(e)) return {done: window.__stops.size};
            window.__stops.add(e);
            const light = (color) => {
                const [r, g, b] = color.match(/[\\d.]+/g).map((v) => v / 255)
                    .map((v) => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
                return 0.2126 * r + 0.7152 * g + 0.0722 * b;
            };
            const style = getComputedStyle(e);
            let behind = e.parentElement;
            while (behind.parentElement && /, 0\\)$/.test(getComputedStyle(behind).backgroundColor))
                behind = behind.parentElement;
            const [low, high] = [light(style.outlineColor), light(getComputedStyle(behind).backgroundColor)]
                .sort((a, b) => a - b);
            // Layout size, so the canvas counts at 100% zoom. A checkbox
            // counts its label, and a divider the wider area around it.
            const box = e.type === 'checkbox' ? e.closest('label') : e;
            const around = getComputedStyle(e, '::before');
            const divider = e.role === 'separator';
            const size = [box.offsetWidth, box.offsetHeight].map((v, i) =>
                Math.max(v, divider ? parseFloat(i ? around.height : around.width) : 0));
            const name = e.ariaLabel || e.name || e.innerText.slice(0, 30) || e.className;
            return {name, size, visible: style.outlineStyle !== 'none' &&
                parseFloat(style.outlineWidth) >= 2 && style.opacity === '1' && (high + 0.05) / (low + 0.05) >= 3};
        """)
        if "done" in stop:
            assert stop["done"] > 5, "Focus never moved"
            return
        if stop:
            assert stop["visible"], ("No clear focus", stop)
            assert min(stop["size"]) >= 24, ("Small target", stop)
    raise AssertionError("Focus never returned")
