import { useQueryClient } from "@tanstack/react-query";
import { ChevronDown, ChevronRight, ChevronUp, CircleSlash } from "lucide-react";
import {
  ActionButton,
  EventPanel,
  eventOccurrence,
  fold,
  hardeningSummary,
  type HardeningSummary,
  ago,
  heldIn,
  IncompleteNotice,
  itemContext,
  itemSentence,
  maxSeverity,
  NotificationControl,
  nowSeconds,
  PageHeader,
  plural,
  readinessItems,
  readinessLeft,
  ReadyDetail,
  reportFigure,
  ReportById,
  reportSeverity,
  reportStatus,
  Select,
  SEVERITY_RANK,
  SeverityBadge,
  SKIP_REASON,
  Skeleton,
  StatusLine,
  StatusTile,
  Timeline,
  useDrilldown,
  useRoomBelow,
  type DecisionPlace,
  type Pinned,
  type TimelineEntry,
  type TileState,
} from "@/design";
import {
  DisconnectedError,
  useHardening,
  useEvents,
  useHistory,
  useOpenItems,
  usePolicy,
  useQuarantined,
  useReadiness,
  useScanItems,
  useStatus,
  type OpenItem,
  type ProtectionStatus,
  type Report,
} from "@/ipc";
import { useShell, type Range } from "@/shell/store";

const RANGES = [
  { value: "24h", label: "Last 24 hours" },
  { value: "7d", label: "Last 7 days" },
] as const satisfies readonly { value: Range; label: string }[];
const RANGE_SECONDS: Partial<Record<Range, number>> = { "24h": 86_400, "7d": 7 * 86_400 };

/** Entries the page leads with; the ones after them are under Show more. */
const FIRST_SHOWN = 3;

/** Entries to review the list shows before the row that opens the rest; one more is shown rather than hidden. */
const PINNED_SHOWN = 7;

const itemKey = (i: Pick<OpenItem, "event">) => `${i.event.source}\0${i.event.key}`;

/** Highest rating first, then newest: the order entries are worked through. */
function ranked(items: readonly OpenItem[]): OpenItem[] {
  return [...items].sort((a, b) => SEVERITY_RANK[b.event.severity] - SEVERITY_RANK[a.event.severity] || b.event.at - a.event.at || b.event.id - a.event.id);
}

/** An entry to review as a life-list row. */
function pinnedEntry(item: OpenItem): TimelineEntry {
  const [entry] = fold([eventOccurrence(item.event)]);
  return { ...(entry as TimelineEntry), id: itemKey(item), summary: itemSentence(item), detail: itemContext(item), open: true };
}

/** "15 entries, 6 rated High": every open entry, so what waits is never understated. */
function countLine(items: OpenItem[]): string {
  const high = items.filter((i) => i.event.severity === "high").length;
  const rated = high === 0 ? "" : `, ${high === items.length ? (high === 1 ? "rated" : "all rated") : `${String(high)} rated`} High`;
  return `${plural(items.length, "entry")}${rated}`;
}

/**
 * The one sentence the eye lands on: how many entries to look at first (the
 * number on the rail and in the tray), and under it how many more can wait.
 * With none open, the calm status line. An incomplete last scan is always said.
 */
function Lead({ first, waiting, status, now }: { first: OpenItem[]; waiting: OpenItem[]; status: ProtectionStatus; now: number }) {
  const scan = status.last_scan;
  const incomplete = scan && reportStatus(scan) === "Incomplete" ? scan : null;
  const open = first.length + waiting.length;
  return (
    <>
      {open > 0 && (
        <div className="flex flex-col gap-0.5">
          <h2 className="m-0 text-title font-semibold text-ink">
            {first.length > 0 ? `${first.length === 1 ? "1 thing" : `${String(first.length)} things`} to look at first` : "Nothing to look at first"}
          </h2>
          {(waiting.length > 0 || first.length > FIRST_SHOWN) && (
            <p className="m-0 text-body text-ink-muted">
              {first.length > FIRST_SHOWN && `The newest ${String(FIRST_SHOWN)} are here; all of them are under Show more. `}
              {waiting.length > 0 && (first.length > 0 ? `${countLine(waiting)}, can wait.` : `${countLine(waiting)}, can wait until you have time.`)}
            </p>
          )}
        </div>
      )}
      {incomplete &&
        (open > 0 ? (
          // With entries waiting, they are what the eye lands on: the gap is one line under them, reasons included.
          <IncompleteScanLine scan={incomplete} />
        ) : (
          <IncompleteNotice
            title={`Your last scan of ${incomplete.subject} is incomplete`}
            coverage={incomplete.coverage}
            errors={incomplete.errors}
          />
        ))}
      {open === 0 && !incomplete && scan && (
        <StatusLine ranAt={scan.created} signaturesUpdated={status.signatures?.updated} now={now} />
      )}
    </>
  );
}

/**
 * "Your last scan of ~/Downloads is incomplete: 1 item not checked (size or
 * count limit reached). Details": what is missing and why, said
 * on the page, with the full coverage in the report beside it.
 */
function IncompleteScanLine({ scan }: { scan: Report }) {
  const open = useDrilldown((s) => s.open);
  const missing = scan.coverage.skipped.length + scan.errors.length;
  const reasons = [...new Set(scan.coverage.skipped.map((s) => SKIP_REASON[s.why].toLowerCase()))];
  if (scan.errors.length > 0) reasons.push(scan.errors.length === 1 ? "an error from the scanner" : "errors from the scanner");
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-body text-ink-muted">
      <CircleSlash aria-hidden size={16} className="shrink-0" />
      <span>
        Your last scan of {scan.subject} is incomplete: {plural(missing, "item")} not checked{reasons.length ? ` (${reasons.join("; ")})` : ""}.
      </span>
      <ActionButton variant="quiet" onClick={() => open({ title: "Last scan", content: <ReportById id={scan.id} /> })}>
        Details
      </ActionButton>
    </div>
  );
}

/** The entries to look at first, each one press from its evidence and its decision. */
function FirstThings({ items, onOpen }: { items: OpenItem[]; onOpen: (item: OpenItem) => void }) {
  if (items.length === 0) return null;
  return (
    <ul data-usage-list="Look at first" aria-label="Look at first" className="m-0 flex list-none flex-col gap-2 p-0">
      {items.map((item) => (
        <li key={itemKey(item)}>
          <button
            type="button"
            aria-haspopup="dialog"
            onClick={() => onOpen(item)}
            className="flex w-full cursor-pointer items-center gap-4 rounded-panel border border-rule-strong bg-surface px-4 py-3 text-left transition-colors hover:bg-ground"
          >
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="text-body font-semibold break-words text-ink">{itemSentence(item)}</span>
              <span className="text-small break-words text-ink-muted">{itemContext(item)}</span>
            </span>
            <SeverityBadge severity={item.event.severity} />
            <ChevronRight aria-hidden size={16} className="shrink-0 text-ink-muted" />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The last scan's flagged files that are not in quarantine yet. */
function useFlaggedFiles(scan: Report | null): number | null {
  const items = useScanItems(scan?.id ?? null);
  const quarantine = useQuarantined();
  if (!scan) return null;
  if (!items.data) return scan.findings.filter((f) => f.severity !== "info").length;
  return items.data.filter((item) => item.detected && !heldIn(quarantine.data, item)).length;
}

/** A result older than a day is shown as such; past a week it no longer counts. */
const DAY = 86_400;

function updatesTile(r: Report | undefined, now: number) {
  if (!r) return { state: "empty" as const, value: "Not checked yet", detail: "Bigman checks once a day, the first time about ten minutes after it starts.", severity: null };
  const age = now - r.created;
  const exploited = r.findings.filter((f) => f.rule === "advisory.exploited").length;
  const restart = r.findings.some((f) => f.rule === "advisory.reboot-required");
  const cves = new Set(r.findings.flatMap((f) => f.evidence.match(/CVE-\d{4}-\d{4,}/g) ?? [])).size;
  const incomplete = reportStatus(r) === "Incomplete";
  if (age > 7 * DAY) {
    return { state: "incomplete" as const, value: "Incomplete", detail: `Last checked ${ago(r.created, now)}; check again.`, severity: null };
  }
  const parts = [
    exploited === 1 ? "1 update fixes an exploited vulnerability" : exploited > 1 ? `${String(exploited)} updates fix exploited vulnerabilities` : "",
    cves ? plural(cves, "CVE") : "",
    restart ? "restart needed" : "",
    incomplete ? "not every source was read" : "",
    age > DAY ? `checked ${ago(r.created, now)}, check again` : `checked ${ago(r.created, now)}`,
  ];
  return {
    state: incomplete && !r.findings.some((f) => f.severity !== "info") ? ("incomplete" as const) : ("ready" as const),
    value: reportFigure(r) ?? reportStatus(r),
    detail: parts.filter(Boolean).join(" · "),
    // An old figure keeps its words but loses its colour.
    severity: age > DAY ? null : reportSeverity(r),
  };
}

/**
 * The next thing to set up, while nothing waits for review: one step, not the
 * whole list, which is in Setup. On a managed laptop only the steps that are
 * the person's own count; the rest is for whoever looks after the computer.
 */
function NextStep({ onOpenSetup }: { onOpenSetup: () => void }) {
  const readiness = useReadiness().data;
  const policy = usePolicy().data;
  const openProtect = useShell((s) => s.openProtect);
  if (!readiness) return null;
  const managed = policy?.managed ?? false;
  // Installing tools and joining groups are an organization's on a managed laptop;
  // only the person at the keyboard can say they recognise their startup files.
  const [step, ...later] = readinessItems(readiness).filter((i) => i.required && !i.done && i.step && (!managed || i.id === "baseline"));
  if (!step) return null;
  // The status strip counts these too, so the two figures add up here.
  const own = managed ? 0 : readinessLeft(readiness) - 1 - later.length;
  return (
    <section aria-labelledby="next-step" className="flex flex-col gap-3 rounded-panel border border-rule bg-surface p-4">
      <div className="flex flex-col gap-0.5">
        <p className="m-0 text-small font-semibold text-ink-muted">Next to set up</p>
        <h2 id="next-step" className="m-0 text-body font-semibold text-ink">
          {step.todo}
        </h2>
      </div>
      <ReadyDetail item={step} readiness={readiness} brief go={{ openProtect: (view) => openProtect(view) }} />
      <div className="flex flex-wrap items-center gap-x-2 text-small text-ink-muted">
        <span>
          {later.length === 0 ? "That is the last one." : `${later.length === 1 ? "1 more" : `${String(later.length)} more`} after this.`}{" "}
          {own > 0 ? `Bigman finishes ${own === 1 ? "one other thing" : `the other ${String(own)}`} on its own.` : "Bigman already checks what it can."}
        </span>
        <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={onOpenSetup}>
          Open Setup
        </ActionButton>
      </div>
    </section>
  );
}

/** Days are loaded from the start of an hour so the query stays put as time passes. */
const hourFloor = (t: number) => Math.floor(t / 3_600) * 3_600;

/** The Hardening tile's second line: the first suggestion and how many like it, the optional ones, and what could not be checked. */
function hardeningDetail(h: HardeningSummary, skipped: number, when: string): string {
  const parts: string[] = [];
  const [first] = h.open;
  if (first) {
    const alike = first.severity === "info" ? h.optional.length : h.toReview.length;
    parts.push(alike > 1 ? `${first.title}, and ${alike - 1} more` : first.title);
    if (h.toReview.length && h.optional.length) parts.push(`${h.optional.length} optional`);
  } else if (!skipped) {
    parts.push("Nothing to change in the settings Bigman checked");
  }
  if (skipped) parts.push(`${plural(skipped, "setting")} not checked`);
  return [...parts, when].join(" · ");
}

export function OverviewPage() {
  const status = useStatus();
  const readiness = useReadiness();
  const openItems = useOpenItems();
  const open = useDrilldown((s) => s.open);
  const close = useDrilldown((s) => s.close);
  const client = useQueryClient();
  const { range, setRange, openProtect, openSetup, setTab, setOpenOnly, overviewMore, setOverviewMore } = useShell();
  const now = nowSeconds();

  const overviewRange: Range = range === "7d" ? "7d" : "24h";
  const rangeLabel = RANGES.find((r) => r.value === overviewRange)?.label ?? "Last 24 hours";
  const since = now - (RANGE_SECONDS[overviewRange] ?? 86_400);
  const events = useEvents(hourFloor(since));
  const disconnected = status.error instanceof DisconnectedError || events.error instanceof DisconnectedError;
  const tileState: TileState = disconnected ? "disconnected" : status.isPending ? "loading" : status.isError ? "incomplete" : "ready";
  const ready = tileState === "ready";
  const data = status.data;
  const left = readiness.data ? readinessLeft(readiness.data) : null;
  // The next thing the person does; with none, what is left is Bigman's own.
  const nextUp = readiness.data ? readinessItems(readiness.data).find((i) => i.required && !i.done && i.step) : undefined;
  const scan = data?.last_scan ?? null;
  const lastUpdates = useHistory().data?.find((r) => r.kind === "Security updates");
  const updates = updatesTile(lastUpdates, now);
  const scanStatus = scan ? reportStatus(scan) : null;
  const scanSeverity = scan ? reportSeverity(scan) : null;
  const flagged = useFlaggedFiles(scan);
  const inRange = (events.data ?? []).filter((e) => e.at >= since);
  const byId = new Map(inRange.map((e) => [String(e.id), e]));
  const toReview = ranked(openItems.data ?? []);
  const first = toReview.filter((i) => i.important);
  const waiting = toReview.filter((i) => !i.important);
  const openKeys = new Set(toReview.map(itemKey));
  // Entries to review lead the list whatever their age; the dated groups hold
  // everything else in the range. The store's counts carry repeats from before
  // the range, so folding needs only the range.
  // Rated and not among the open items: it was dealt with, and its row says so.
  const entries = fold(inRange.filter((e) => !openKeys.has(itemKey({ event: e }))).map(eventOccurrence)).map((e) => ({ ...e, closed: e.severity !== "info" && openItems.data !== undefined }));
  const shown = toReview.length > PINNED_SHOWN + 1 ? toReview.slice(0, PINNED_SHOWN) : toReview;
  const pinned: Pinned = {
    label: "To review",
    entries: shown.map(pinnedEntry),
    more: { count: toReview.length - shown.length, label: `${plural(toReview.length - shown.length, "more entry")} to review, in Activity` },
  };
  const [listStart, listHeight] = useRoomBelow(320);
  const hardening = useHardening();
  const harden = hardening.data ? hardeningSummary(hardening.data) : null;
  const hardenSkipped = hardening.data?.report.coverage.skipped.length ?? 0;
  const hardenIncomplete = hardening.data ? reportStatus(hardening.data.report) === "Incomplete" : false;
  // A tile that switches tabs moves focus to the new page's heading, as the digit keys do.
  const focusPage = () => requestAnimationFrame(() => document.querySelector<HTMLElement>("main h1")?.focus());
  const openHardening = () => {
    openProtect("hardening");
    focusPage();
  };
  // Where an entry to review is decided when its panel cannot hold the decision: its Protect view, at the thing itself.
  const decideAt = (place: DecisionPlace, key: string) => {
    openProtect(place, key);
    focusPage();
  };
  // Every entry opens here, beside the list, with its decision at the foot of
  // the panel. Next moves on to the entry after it in the same order; when the
  // one shown was just closed, that is the entry now in its place.
  const openEntry = (item: OpenItem, at: number) => {
    const next = () => {
      const now = ranked(client.getQueryData<OpenItem[]>(["open-items"]) ?? []);
      const here = now.findIndex((i) => itemKey(i) === itemKey(item));
      const to = here >= 0 ? here + 1 : at;
      const following = now[to] ?? now.find((i) => itemKey(i) !== itemKey(item));
      if (following) openEntry(following, now.indexOf(following));
      else close();
    };
    open({
      title: itemSentence(item),
      content: <EventPanel event={item.event} onDecide={decideAt} />,
      next: toReview.length > 1 ? { label: "Next to review", run: next } : undefined,
    });
  };
  const showAllToReview = () => {
    setOpenOnly(true);
    setTab("activity");
    focusPage();
  };

  return (
    <>
      <PageHeader title="Overview" />
      <div className="flex flex-col gap-5 px-6 py-5">
        {!disconnected && <NotificationControl />}
        {disconnected && (
          <IncompleteNotice
            kind="disconnected"
            errors={[status.error?.message ?? events.error?.message ?? ""]}
            action={
              // The desktop shell starts bigmand when a request cannot connect.
              <ActionButton onClick={() => void Promise.all([status.refetch(), events.refetch()])}>
                Start background checks
              </ActionButton>
            }
          />
        )}
        {status.isError && !disconnected && (
          <IncompleteNotice title="Bigman could not report its status" errors={[status.error.message]} />
        )}
        {data && openItems.data && <Lead first={first} waiting={waiting} status={data} now={now} />}
        {!disconnected && <FirstThings items={first.slice(0, FIRST_SHOWN)} onOpen={(item) => openEntry(item, toReview.indexOf(item))} />}
        {/* With something to look at first, the status strip says what is left to set up. */}
        {!disconnected && openItems.data && first.length === 0 && <NextStep onOpenSetup={openSetup} />}
        {openItems.isError && !disconnected && (
          <IncompleteNotice title="Entries to review could not be listed" errors={[openItems.error.message]} />
        )}

        {!disconnected && (
          <div>
            <ActionButton variant="secondary" aria-expanded={overviewMore} aria-controls="overview-more" onClick={() => setOverviewMore(!overviewMore)}>
              {overviewMore ? <ChevronUp aria-hidden size={16} /> : <ChevronDown aria-hidden size={16} />}
              {overviewMore ? "Show less" : "Show more"}
            </ActionButton>
          </div>
        )}
        {(overviewMore || disconnected) && (
        <div id="overview-more" className="flex flex-col gap-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="m-0 text-body font-semibold text-ink">{toReview.length > 0 ? `Findings to review: ${countLine(toReview)}.` : "Checks and recent entries"}</h2>
          <Select label="Time range" hideLabel value={overviewRange} options={RANGES} onChange={setRange} />
        </div>
        <section aria-label="Status" className="grid grid-cols-2 gap-3 xl:grid-cols-4">
          <StatusTile
            label="Readiness"
            state={disconnected ? "disconnected" : readiness.isPending ? "loading" : readiness.isError ? "incomplete" : "ready"}
            value={left === null ? undefined : left === 0 ? "Ready" : left === 1 ? "1 thing left" : `${String(left)} things left`}
            detail={left === null ? undefined : left === 0 ? "Everything Bigman needs for its checks is in place" : nextUp ? `Next: ${nextUp.todo}` : "Bigman is finishing the rest on its own; Setup shows what"}
            onOpen={readiness.data ? openSetup : undefined}
            opens="tab"
          />
          <StatusTile
            label="Last scan"
            state={ready && !scan ? "empty" : tileState}
            value={
              !scan
                ? "No scans yet"
                : scanStatus === "Findings to review"
                  ? flagged
                    ? `${plural(flagged, "file")} to review`
                    : "In quarantine"
                  : scanStatus === "Incomplete"
                    ? "Incomplete"
                    : "No findings"
            }
            detail={
              !ready
                ? undefined
                : !scan
                  ? "Scans of Downloads appear here."
                  : scanStatus === "Incomplete"
                    ? `${plural(scan.coverage.skipped.length + scan.errors.length, "item")} not checked · ${ago(scan.created, now)}`
                    : `${scan.subject} · ${ago(scan.created, now)}`
            }
            // Files already in quarantine no longer need review.
            severity={scanSeverity === "info" || !flagged ? null : scanSeverity}
            onOpen={scan ? () => open({ title: "Last scan", content: <ReportById id={scan.id} /> }) : undefined}
          />
          <StatusTile
            label="Hardening"
            state={
              !ready
                ? tileState
                : hardening.isPending
                  ? "loading"
                  : hardening.isError
                    ? "incomplete"
                    : harden?.open.length
                      ? "ready"
                      : hardenIncomplete
                        ? "incomplete"
                        : "empty"
            }
            value={
              harden?.toReview.length
                ? `${harden.toReview.length} to review`
                : harden?.optional.length
                  ? `${harden.optional.length} optional`
                  : "No suggestions"
            }
            detail={hardening.data && harden ? hardeningDetail(harden, hardenSkipped, ago(hardening.data.report.created, now)) : undefined}
            severity={harden ? (maxSeverity(harden.toReview.map((s) => s.severity)) ?? null) : null}
            onOpen={hardening.data ? openHardening : undefined}
            opens="tab"
          />
          <StatusTile
            label="Updates"
            state={ready ? updates.state : tileState}
            value={updates.value}
            detail={ready ? updates.detail : undefined}
            severity={updates.severity === "info" ? null : updates.severity}
            onOpen={
              !ready
                ? undefined
                : lastUpdates
                  ? () => open({ title: "Security updates", content: <ReportById id={lastUpdates.id} /> })
                  : () => openProtect("updates")
            }
            opens={lastUpdates ? "panel" : "tab"}
          />
        </section>

        <section ref={listStart} aria-label="Entries" className="flex flex-col gap-3">
          {disconnected ? (
            <p className="m-0 text-body text-ink-muted">Entries appear once background checks are running again.</p>
          ) : events.isPending ? (
            <Skeleton shape="rows" count={4} />
          ) : (
            <Timeline
              label={toReview.length > 0 ? `Entries to review, then the ${rangeLabel.toLowerCase()}` : rangeLabel}
              entries={entries}
              pinned={pinned}
              onMore={showAllToReview}
              now={now}
              height={listHeight}
              onOpen={(entry) => {
                const at = toReview.findIndex((i) => itemKey(i) === entry.id);
                const item = toReview[at];
                if (item) return openEntry(item, at);
                const event = byId.get(entry.id);
                if (event) open({ title: entry.summary, content: <EventPanel event={event} onDecide={decideAt} /> });
              }}
              empty={
                <>
                  <p className="m-0 max-w-[56ch]">
                    New connections, listening programs, package installs and every check are entered here the first time
                    they are seen; repeats fold under them. Bigman enters them on its own.
                  </p>
                  <ActionButton onClick={() => setTab("inspect")}>Inspect a file or folder</ActionButton>
                </>
              }
            />
          )}
        </section>
        </div>
        )}
      </div>
    </>
  );
}
