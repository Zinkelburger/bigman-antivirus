import { useVirtualizer } from "@tanstack/react-virtual";
import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check, ChevronRight } from "lucide-react";
import { formatDate, formatDay, formatTime, plural } from "../format";
import { layout, type Pinned, type TimelineEntry } from "../timeline";
import { FirstSeenMarker } from "./FirstSeenMarker";
import { SeverityBadge } from "./SeverityBadge";
import { Tally } from "./Tally";

interface TimelineProps {
  label: string;
  entries: readonly TimelineEntry[];
  /** Entries held above the dated groups, under their own heading: the ones waiting for a decision. */
  pinned?: Pinned | undefined;
  /** Opens what the pinned group's "more" row stands for. */
  onMore?: (() => void) | undefined;
  now: number;
  onOpen?: ((entry: TimelineEntry) => void) | undefined;
  /** Shown inside the list frame when there are no entries: what would appear, and one action. */
  empty?: ReactNode;
  /** Visible height; the list is virtualized beyond it. */
  height?: number;
}

// Estimates only: rows measure themselves, so wrapped sentences get their full height.
const DAY_HEIGHT = 36;
const ENTRY_HEIGHT = 40;
const FOLDED_HEIGHT = 56;

/**
 * The life list: entries waiting for a decision pinned on top when given, then
 * dated groups, first sightings first, repeats folded with a tally.
 */
export function Timeline({ label, entries, pinned, onMore, now, onOpen, empty, height = 420 }: TimelineProps) {
  const rows = useMemo(() => layout(entries, now, pinned), [entries, now, pinned]);
  // Everything the arrow keys stop on: entries, and the row that opens the rest.
  const entryIndexes = useMemo(() => rows.flatMap((r, i) => (r.kind === "day" ? [] : [i])), [rows]);
  const [active, setActive] = useState(0);
  const [focused, setFocused] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const base = useId();
  // TanStack Virtual returns functions that the React Compiler cannot memoize.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtual = useVirtualizer({
    count: rows.length,
    // Measured heights follow the row, not its position: an entry that leaves
    // the list must not lend its height to the one that takes its place.
    getItemKey: (i) => rows[i]?.key ?? i,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => {
      const row = rows[i];
      if (row?.kind === "day") return DAY_HEIGHT;
      if (row?.kind !== "entry") return ENTRY_HEIGHT;
      return row.entry.count > 1 || row.entry.detail ? FOLDED_HEIGHT : ENTRY_HEIGHT;
    },
    overscan: 16,
    initialRect: { width: 800, height },
  });
  const current = Math.min(active, Math.max(0, entryIndexes.length - 1));
  const optionId = (rowIndex: number) => `${base}-${rowIndex}`;
  // The frame ends on a whole row, so no entry's text is cut by its bottom edge
  // before you scroll: the rows that fit in `height`, as measured (wrapped
  // sentences included), plus the frame's two border pixels.
  const total = virtual.getTotalSize();
  const inner = height - 2;
  const fit =
    total <= inner
      ? total
      : virtual.measurementsCache.reduce((end, row) => (row.end <= inner ? Math.max(end, row.end) : end), 0) || inner;

  if (rows.length === 0) {
    return (
      <div className="flex flex-col rounded-panel border border-rule bg-surface">
        <div className="flex flex-col items-start gap-3 px-4 py-5 text-body text-ink-muted">{empty}</div>
      </div>
    );
  }

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const move = (to: number) => {
      event.preventDefault();
      const next = Math.max(0, Math.min(entryIndexes.length - 1, to));
      setActive(next);
      virtual.scrollToIndex(entryIndexes[next] ?? 0, { align: "auto" });
    };
    if (event.key === "ArrowDown") move(current + 1);
    else if (event.key === "ArrowUp") move(current - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(entryIndexes.length - 1);
    else if (event.key === "Enter") {
      const row = rows[entryIndexes[current] ?? -1];
      if (row?.kind === "entry" && onOpen) {
        event.preventDefault();
        onOpen(row.entry);
      } else if (row?.kind === "more" && onMore) {
        event.preventDefault();
        onMore();
      }
    }
  };

  return (
    <div ref={scroller} className="relative overflow-auto rounded-panel border border-rule bg-surface" style={{ maxHeight: fit + 2 }}>
      <div
        role="listbox"
        aria-label={label}
        tabIndex={0}
        aria-activedescendant={entryIndexes.length ? optionId(entryIndexes[current] ?? 0) : undefined}
        onKeyDown={onKeyDown}
        onFocus={(e) => setFocused(e.target === e.currentTarget)}
        onBlur={() => setFocused(false)}
        className="relative focus-visible:outline-offset-[-2px]"
        style={{ height: virtual.getTotalSize() }}
      >
        {virtual.getVirtualItems().map((item) => {
          const row = rows[item.index];
          if (!row) return null;
          const style = { transform: `translateY(${item.start}px)` };
          if (row.kind === "day") {
            return (
              <div
                key={row.key}
                ref={virtual.measureElement}
                data-index={item.index}
                role="presentation"
                className="absolute inset-x-0 flex h-9 items-end border-b border-rule-strong bg-surface px-4 pb-1.5 text-small font-semibold text-ink"
                style={style}
              >
                {row.label}
              </div>
            );
          }
          // The keyboard cursor shows only while the list has focus.
          const selected = focused && entryIndexes[current] === item.index;
          if (row.kind === "more") {
            return (
              <div
                key={row.key}
                ref={virtual.measureElement}
                data-index={item.index}
                id={optionId(item.index)}
                role="option"
                aria-selected={selected}
                onClick={() => {
                  setActive(entryIndexes.indexOf(item.index));
                  onMore?.();
                }}
                className={`absolute inset-x-0 flex min-h-10 cursor-pointer items-center gap-1 border-b border-rule py-2 pr-4 pl-[7.875rem] font-semibold text-ink ${selected ? "bg-sunken" : "hover:bg-ground"}`}
                style={style}
              >
                {row.label}
                <ChevronRight aria-hidden size={15} className="text-ink-muted" />
              </div>
            );
          }
          const { entry } = row;
          const Icon = entry.icon;
          // A pinned entry can be from an earlier day: it then shows its date.
          const earlier = row.pinned === true && formatDay(entry.at, now) !== "Today";
          return (
            <div
              key={row.key}
              ref={virtual.measureElement}
              data-index={item.index}
              id={optionId(item.index)}
              role="option"
              aria-selected={selected}
              onClick={() => {
                setActive(entryIndexes.indexOf(item.index));
                onOpen?.(entry);
              }}
              className={`absolute inset-x-0 grid min-h-10 grid-cols-[3rem_1rem_1rem_minmax(0,1fr)_auto] items-start gap-x-2.5 border-b border-rule px-4 py-2 animate-[bigman-row-in_200ms_ease-out] ${onOpen ? "cursor-pointer" : ""} ${selected ? "bg-sunken" : "hover:bg-ground"}`}
              style={style}
            >
              <span className="sr-only">{row.day}, </span>
              <time dateTime={new Date(entry.at * 1000).toISOString()} className="pt-0.5 text-right text-small whitespace-nowrap text-ink-muted">
                {earlier ? formatDate(entry.at) : formatTime(entry.at)}
              </time>
              <span className="flex justify-center pt-1">{entry.firstSeen && <FirstSeenMarker compact />}</span>
              <span className="flex justify-center pt-0.5 text-ink-muted">
                {Icon && <Icon aria-hidden size={15} />}
                <span className="sr-only">{entry.source}: </span>
              </span>
              <span className="flex min-w-0 flex-col">
                {/* In the pinned group every row is open, so weight would mark nothing. */}
                <span className={`line-clamp-2 break-words text-ink ${entry.open && !row.pinned ? "font-semibold" : ""}`} title={entry.summary}>
                  {entry.open && !row.pinned && <span className="sr-only">To review: </span>}
                  {entry.summary}
                </span>
                {entry.detail && (
                  <span className="truncate text-small text-ink-muted" title={entry.detail}>
                    {entry.detail}
                  </span>
                )}
                {entry.count > 1 && (
                  <span className="flex items-center gap-2 text-small text-ink-muted">
                    <Tally count={entry.count} />
                    seen {plural(entry.count, "time")}, first on {formatDate(entry.firstAt)}
                  </span>
                )}
              </span>
              <span className="flex items-center justify-end gap-2">
                {/* Its rating stays; that it no longer waits is said beside it, in words. */}
                {entry.closed && entry.severity !== "info" && (
                  <span className="inline-flex items-center gap-1 text-small whitespace-nowrap text-ink-muted">
                    <Check aria-hidden size={13} strokeWidth={2} />
                    Dealt with
                  </span>
                )}
                {entry.severity !== "info" && <SeverityBadge severity={entry.severity} />}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
