import { useId, useRef, type KeyboardEvent } from "react";

interface SegmentedTabsProps<T extends string> {
  label: string;
  /** `count` is how many entries to review the view holds. */
  tabs: readonly { id: T; label: string; count?: number | undefined }[];
  active: T;
  onSelect: (id: T) => void;
}

/**
 * Sub-views inside one tab (Protect, Activity, Setup), in one row. WAI-ARIA
 * tabs: arrow keys move between them, the panel is labelled by the selected tab.
 */
export function SegmentedTabs<T extends string>({ label, tabs, active, onSelect }: SegmentedTabsProps<T>) {
  const base = useId();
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
  return (
    // The rule runs the page's full width; the tabs keep to the content's.
    <div className="!max-w-none border-b border-rule">
      <div role="tablist" aria-label={label} className="flex max-w-[84rem] gap-1 px-6">
      {tabs.map((t, i) => {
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
            tabIndex={selected ? 0 : -1}
            onClick={() => onSelect(t.id)}
            onKeyDown={(e) => onKeyDown(e, i)}
            className={`-mb-px inline-flex h-10 cursor-pointer items-center gap-1.5 whitespace-nowrap border-b-2 px-2 text-body min-[1100px]:px-3 transition-colors duration-150 ${selected ? "border-ink font-semibold text-ink" : "border-transparent text-ink-muted hover:text-ink"}`}
          >
            {t.label}
            {t.count ? <span className="text-small text-ink-muted">{t.count}</span> : null}
          </button>
        );
      })}
    </div>
    </div>
  );
}
