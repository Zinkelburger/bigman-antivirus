import { useId, useRef, type KeyboardEvent } from "react";

interface SegmentedTabsProps<T extends string> {
  label: string;
  /**
   * `group` names the question a run of tabs answers ("To review", "Records
   * and tools"); a new group starts with its name and a rule before it.
   * `count` is how many entries to review the view holds.
   */
  tabs: readonly { id: T; label: string; count?: number | undefined; group?: string | undefined }[];
  active: T;
  onSelect: (id: T) => void;
}

/**
 * Sub-views inside one tab (Protect, Inspect). WAI-ARIA tabs: arrow keys move
 * between them, the panel is labelled by the selected tab.
 */
export function SegmentedTabs<T extends string>({ label, tabs, active, onSelect }: SegmentedTabsProps<T>) {
  const base = useId();
  // Grouped tabs sit one group to a row, each row named by the question it answers.
  const groups = [...new Set(tabs.map((t) => t.group))];
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = (index + step + tabs.length) % tabs.length;
    const tab = tabs[next];
    if (tab) {
      onSelect(tab.id);
      refs.current[next]?.focus();
    }
  };
  const groupId = (g: string | undefined) => `${base}-group-${String(groups.indexOf(g))}`;
  const tab = (t: (typeof tabs)[number], i: number) => {
    const selected = t.id === active;
    return (
      <button
        key={t.id}
        ref={(el) => {
          refs.current[i] = el;
        }}
        id={`${base}-${t.id}`}
        type="button"
        role="tab"
        aria-selected={selected}
        aria-label={t.count ? `${t.label}, ${String(t.count)} to review` : undefined}
        aria-describedby={groups.length > 1 ? groupId(t.group) : undefined}
        tabIndex={selected ? 0 : -1}
        onClick={() => onSelect(t.id)}
        onKeyDown={(e) => onKeyDown(e, i)}
        className={`-mb-px inline-flex h-10 cursor-pointer items-center gap-1.5 whitespace-nowrap border-b-2 px-2 text-body min-[1100px]:px-3 transition-colors duration-150 ${selected ? "border-ink font-semibold text-ink" : "border-transparent text-ink-muted hover:text-ink"}`}
      >
        {t.label}
        {t.count ? <span className="text-small text-ink-muted">{t.count}</span> : null}
      </button>
    );
  };
  if (groups.length < 2) {
    return (
      <div role="tablist" aria-label={label} className="flex gap-1 border-b border-rule px-6">
        {tabs.map(tab)}
      </div>
    );
  }
  return (
    <div role="tablist" aria-label={label} className="flex flex-col border-b border-rule px-6">
      {groups.map((g, row) => (
        <div key={g ?? row} role="presentation" className={`flex items-end gap-1 ${row > 0 ? "border-t border-rule" : ""}`}>
          {/* Named for screen readers through each tab's description. */}
          <span id={groupId(g)} className="flex h-10 w-32 shrink-0 items-center text-small text-ink-muted">
            {g}
          </span>
          {tabs.map((t, i) => (t.group === g ? tab(t, i) : null))}
        </div>
      ))}
    </div>
  );
}
