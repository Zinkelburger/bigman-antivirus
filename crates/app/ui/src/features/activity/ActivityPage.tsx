import { useMemo, useState } from "react";
import {
  ActionButton,
  DaemonGate,
  EmptyState,
  EventPanel,
  eventOccurrence,
  FilterChips,
  fold,
  IncompleteNotice,
  itemContext,
  itemSentence,
  nowSeconds,
  PageHeader,
  SearchField,
  SegmentedTabs,
  SendingNote,
  Skeleton,
  SourceGapLine,
  Timeline,
  useDrilldown,
  useRoomBelow,
} from "@/design";
import { useEvents, useOpenItems, type Event, type Severity } from "@/ipc";
import { useShell } from "@/shell/store";
import { DecisionsView } from "./DecisionsView";

const TO_REVIEW = [{ value: "open", label: "To review" }] as const;

const SEVERITIES: readonly { value: Severity; label: string }[] = [
  { value: "high", label: "High" },
  { value: "review", label: "Review" },
  { value: "info", label: "Info" },
];

const VIEWS = [
  { id: "entries", label: "Entries" },
  { id: "decisions", label: "Decisions" },
] as const;

/**
 * Two lists: everything Bigman entered, by day; and what was decided about
 * the entries that needed a decision, with the way to take each one back.
 */
export function ActivityPage() {
  const { activityView, setActivityView } = useShell();
  return (
    <>
      {activityView === "entries" ? <Entries /> : <PageHeader title="Activity" />}
      {activityView === "decisions" && (
        <>
          <SegmentedTabs label="Activity" tabs={VIEWS} active={activityView} onSelect={setActivityView} />
          <div role="tabpanel" aria-label="Decisions" className="px-6 py-5">
            <DaemonGate>
              <DecisionsView />
            </DaemonGate>
          </div>
        </>
      )}
    </>
  );
}

function Entries() {
  const { activityView, setActivityView } = useShell();
  const events = useEvents(0);
  const openItems = useOpenItems();
  const open = useDrilldown((s) => s.open);
  const { openOnly, setOpenOnly, openProtect } = useShell();
  const [search, setSearch] = useState("");
  const [sources, setSources] = useState<Set<string>>(new Set());
  const [severities, setSeverities] = useState<Set<Severity>>(new Set());
  const now = nowSeconds();
  const [listStart, listHeight] = useRoomBelow<HTMLDivElement>(320);

  const byId = useMemo(() => new Map<string, Event>((events.data ?? []).map((e) => [String(e.id), e])), [events.data]);
  // A row is to review while its item is open; the row folds every entry of that
  // item, and says what was found, as Overview's list does.
  const openByKey = useMemo(() => new Map((openItems.data ?? []).map((i) => [`${i.event.source}\0${i.event.key}`, i])), [openItems.data]);
  const openKnown = openItems.data !== undefined;
  const folded = useMemo(
    () =>
      fold((events.data ?? []).map(eventOccurrence)).map((e) => {
        const event = byId.get(e.id);
        const item = event && openByKey.get(`${event.source}\0${event.key}`);
        // Rated and not open: it was dealt with, and its row says so.
        return item ? { ...e, open: true, summary: itemSentence(item), detail: itemContext(item) } : { ...e, open: false, closed: e.severity !== "info" && openKnown };
      }),
    [events.data, byId, openByKey, openKnown],
  );
  const openCount = folded.filter((e) => e.open).length;
  // Counts are of rows on screen, not of raw events.
  const sourceOptions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const e of folded) counts.set(e.source, (counts.get(e.source) ?? 0) + 1);
    // Alphabetical, so a chip stays put as counts change.
    return [...counts].sort((a, b) => a[0].localeCompare(b[0])).map(([value, count]) => ({ value, label: value, count }));
  }, [folded]);
  const entries = useMemo(() => {
    const needle = search.trim().toLowerCase();
    // Search reads what a row stands for: its sentence, evidence and rule.
    const matches = (id: string, summary: string) => {
      const e = byId.get(id);
      return [summary, e?.evidence ?? "", e?.rule ?? ""].some((text) => text.toLowerCase().includes(needle));
    };
    return folded.filter(
      (e) =>
        (!openOnly || e.open) &&
        (sources.size === 0 || sources.has(e.source)) &&
        (severities.size === 0 || severities.has(e.severity)) &&
        (!needle || matches(e.id, e.summary)),
    );
  }, [folded, byId, search, sources, severities, openOnly]);
  const filtering = search !== "" || sources.size > 0 || severities.size > 0 || openOnly;

  return (
    <>
      <PageHeader
        title="Activity"
        controls={<SearchField value={search} onChange={setSearch} label="Search activity" />}
      />
      <SegmentedTabs label="Activity" tabs={VIEWS} active={activityView} onSelect={setActivityView} />
      <div role="tabpanel" aria-label="Entries" className="flex flex-col gap-4 px-6 py-5">
        <DaemonGate>
          <SendingNote about="entries" />
          <SourceGapLine />
          {events.isError ? (
            <IncompleteNotice title="Activity could not be loaded" errors={[events.error.message]} />
          ) : events.isPending ? (
            <Skeleton shape="rows" count={8} />
          ) : folded.length === 0 ? (
            <EmptyState>
              Your programs&apos; first connections, new listening programs, package installs, SELinux and AppArmor
              denials and every check you run are entered here by day, with repeats folded under their first sighting.
            </EmptyState>
          ) : (
            <>
              {/* Two rows: what to show and how it is rated, then where it came from. */}
              <div className="grid grid-cols-[max-content_minmax(0,1fr)] items-center gap-x-3 gap-y-2">
                <span aria-hidden className="text-small font-semibold text-ink-muted">Show</span>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                  <FilterChips
                    label="Show only entries to review"
                    options={TO_REVIEW.map((o) => ({ ...o, count: openCount }))}
                    selected={new Set(openOnly ? ["open"] : [])}
                    onChange={(next) => setOpenOnly(next.has("open"))}
                  />
                  <span aria-hidden className="h-5 w-px bg-rule" />
                  <FilterChips label="Filter by severity" options={SEVERITIES} selected={severities} onChange={setSeverities} />
                </div>
                <span aria-hidden className="text-small font-semibold text-ink-muted">Source</span>
                <FilterChips label="Filter by source" options={sourceOptions} selected={sources} onChange={setSources} />
              </div>
              <div ref={listStart}>
              <Timeline
                label="Activity"
                entries={entries}
                now={now}
                height={listHeight}
                onOpen={(entry) => {
                  const event = byId.get(entry.id);
                  if (!event) return;
                  open({ title: entry.summary, content: <EventPanel event={event} onDecide={openProtect} /> });
                }}
                empty={
                  filtering ? (
                    <>
                      <p className="m-0">Nothing matches these filters.</p>
                      <ActionButton
                        onClick={() => {
                          setSearch("");
                          setSources(new Set());
                          setSeverities(new Set());
                          setOpenOnly(false);
                        }}
                      >
                        Clear filters
                      </ActionButton>
                    </>
                  ) : null
                }
              />
              </div>
            </>
          )}
        </DaemonGate>
      </div>
    </>
  );
}
