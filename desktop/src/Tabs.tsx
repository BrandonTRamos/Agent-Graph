// The standard tab pattern: one Tab stop, and arrow keys, Home and End
// select a tab. Spread `tabPanel` with the same id on each tab's panel.
export function Tabs({
  id,
  label,
  names,
  selected,
  select,
  className,
  tabClass,
}: {
  // From useId, unique to this row of tabs.
  id: string;
  label: string;
  // Single words, as they also form the element IDs.
  names: string[];
  selected: string;
  select: (name: string) => void;
  className?: string;
  tabClass?: string;
}) {
  function move(event: React.KeyboardEvent<HTMLDivElement>) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    const index = names.indexOf(selected);
    const target = {
      ArrowLeft: (index || names.length) - 1,
      ArrowRight: (index + 1) % names.length,
      Home: 0,
      End: names.length - 1,
    }[event.key];
    if (target === undefined) return;
    event.preventDefault();
    select(names[target]);
    (event.currentTarget.children[target] as HTMLElement).focus();
  }
  return (
    <div
      role="tablist"
      aria-label={label}
      className={className}
      onKeyDown={move}
    >
      {names.map((name) => (
        <button
          key={name}
          role="tab"
          id={`${id}-${name}`}
          className={tabClass}
          aria-selected={name === selected}
          // Other panels may not be in the document.
          aria-controls={name === selected ? `${id}-${name}-panel` : undefined}
          tabIndex={name === selected ? 0 : -1}
          onClick={() => select(name)}
        >
          {name}
        </button>
      ))}
    </div>
  );
}

export function tabPanel(id: string, name: string) {
  return {
    role: "tabpanel",
    id: `${id}-${name}-panel`,
    "aria-labelledby": `${id}-${name}`,
    // Focusable, so the keyboard can reach and scroll plain text.
    tabIndex: 0,
  };
}
