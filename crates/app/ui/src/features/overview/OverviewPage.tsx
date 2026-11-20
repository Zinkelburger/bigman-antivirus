import type { ColumnDef } from "@tanstack/react-table";
import { useState } from "react";
import {
  ActionButton,
  AutomaticChecks,
  DataTable,
  detailKey,
  EventPanel,
  eventOccurrence,
  fold,
  hardeningSummary,
  type HardeningSummary,
  ago,
  heldIn,
  IncompleteNotice,
  KeyValue,
  maxSeverity,
  nowSeconds,
  PageHeader,
  placeOf,
  plural,
  ProgressRow,
  reportFigure,
  ReportById,
  ReportPanel,
  reportSeverity,
  reportStatus,
  Select,
  SEVERITY_RANK,
  SeverityBadge,
  signatureAge,
  sourceLabel,
  Skeleton,
  StatusLine,
  StatusTile,
  Timeline,
  useDrilldown,
  useToasts,
  type DecisionPlace,
  type TileState,
} from "@/design";
import {
  DisconnectedError,
  useCheck,
  useHardening,
  useEvents,
  useHistory,
  useOpenItems,
  usePreferences,
  useQuarantined,
  useScanItems,
  useStatus,
  type OpenItem,
  type ProtectionStatus,
  type Report,
  type ToolState,
} from "@/ipc";
import { useShell, type Range } from "@/shell/store";

const RANGES = [
  { value: "24h", label: "Last 24 hours" },
  { value: "7d", label: "Last 7 days" },
] as const satisfies readonly { value: Range; label: string }[];
const RANGE_SECONDS: Partial<Record<Range, number>> = { "24h": 86_400, "7d": 7 * 86_400 };

const toolColumns: ColumnDef<ToolState>[] = [
  { accessorKey: "name", header: "Tool", meta: { mono: true, width: "10rem" } },
  { accessorKey: "purpose", header: "Adds" },
  { id: "available", header: "Installed", accessorFn: (t) => (t.available ? "Yes" : "No"), meta: { width: "6rem" } },
];

/** Readiness of Bigman's own tools. Not a finding about the machine, so never a severity. */
function readiness(status: ProtectionStatus, now: number) {
  const installed = status.tools.filter((t) => t.available).length;
  const signatures = status.signatures;
  // Name the one thing to do, not a vague "needs setup". Canaries are optional:
  // the monitor only matters once you set one up.
  const value = !signatures
    ? "No signatures yet"
    : signatures.stale
      ? "Signatures out of date"
      : status.monitor_expected && !status.monitor
        ? "Canary files not watched"
        : "Ready";
  const age = signatures ? `Signatures ${signatureAge(signatures.updated, now)}` : "File scans need ClamAV signatures";
  return { value, detail: `${age} · ${installed} of ${status.tools.length} optional tools`, installed };
}

function ToolsPanel({ status, now }: { status: ProtectionStatus; now: number }) {
  const r = readiness(status, now);
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 max-w-[56ch] text-ink-muted">
        These are Bigman&apos;s own tools, not findings about your computer. Missing tools only limit the checks that
        need them.
      </p>
      <KeyValue
        items={[
          {
            label: "Canary files",
            value: status.monitor
              ? `Watched: ${status.monitor.watched} of ${plural(status.monitor.configured, "file")}`
              : status.monitor_expected
                ? "Not watched. Reads of decoy files are not noticed."
                : "Not set up. Canaries are optional; Protect › Canaries sets one up.",
          },
          {
            label: "Malware signatures",
            value: status.signatures
              ? `${signatureAge(status.signatures.updated, now)}, in ${status.signatures.location}`
              : "None yet. File scans need ClamAV signatures.",
          },
          { label: "Optional tools", value: `${r.installed} of ${status.tools.length} installed` },
        ]}
      />
      <DataTable
        label="Optional tools"
        columns={toolColumns}
        data={status.tools}
        getRowId={(t) => t.name}
        initialSorting={[{ id: "available", desc: false }]}
        height={420}
      />
    </div>
  );
}

const openColumns = (now: number): ColumnDef<OpenItem>[] => [
  {
    id: "what",
    header: "What",
    accessorFn: (i) => i.event.summary,
    // The sentence is the finding: it wraps to two lines rather than being cut.
    cell: ({ row }) => <span className="line-clamp-2 whitespace-normal text-ink">{row.original.event.summary}</span>,
  },
  { id: "where", header: "Noticed by", accessorFn: (i) => sourceLabel(i.event.source), meta: { width: "9rem" } },
  {
    id: "when",
    header: "When",
    accessorFn: (i) => i.event.at,
    cell: ({ row }) => ago(row.original.event.at, now),
    meta: { width: "8rem" },
  },
  {
    id: "seen",
    header: "Seen",
    accessorFn: (i) => i.event.seen_before + 1,
    cell: ({ row }) => (row.original.event.seen_before === 0 ? "Once" : plural(row.original.event.seen_before + 1, "time")),
    meta: { width: "6rem", align: "right" },
  },
  {
    id: "severity",
    header: "Severity",
    accessorFn: (i) => SEVERITY_RANK[i.event.severity],
    cell: ({ row }) => <SeverityBadge severity={row.original.event.severity} />,
    meta: { width: "7rem", align: "right" },
  },
];

const OPEN_ROW_HEIGHT = 56;

/**
 * The one sentence the eye lands on, then the entries to review themselves, or
 * the calm status line. The count is the open items: the number on the rail,
 * the tray and in notifications.
 */
function ResultLine({
  items,
  status,
  now,
  onOpen,
}: {
  items: OpenItem[];
  status: ProtectionStatus;
  now: number;
  onOpen: (item: OpenItem) => void;
}) {
  const scan = status.last_scan;
  const incomplete = scan && reportStatus(scan) === "Incomplete" ? scan : null;
  const high = items.filter((i) => i.event.severity === "high").length;
  return (
    <>
      {items.length > 0 && (
        <section aria-labelledby="to-review" className="flex flex-col gap-3">
          <h2 id="to-review" className="m-0 text-body font-semibold text-ink">
            Findings to review: {plural(items.length, "entry")}
            {high > 0 && `, ${high === items.length ? (high === 1 ? "rated" : "all rated") : `${String(high)} rated`} High`}.
          </h2>
          <DataTable
            label="Entries to review"
            columns={openColumns(now)}
            data={items}
            getRowId={(i) => `${i.event.source}\0${i.event.key}`}
            onOpen={onOpen}
            rowHeight={OPEN_ROW_HEIGHT}
            height={Math.min(360, 34 + items.length * OPEN_ROW_HEIGHT)}
          />
        </section>
      )}
      {incomplete && (
        <IncompleteNotice
          title={`Your last scan of ${incomplete.subject} is incomplete`}
          coverage={incomplete.coverage}
          errors={incomplete.errors}
        />
      )}
      {items.length === 0 && !incomplete && scan && (
        <StatusLine ranAt={scan.created} signaturesUpdated={status.signatures?.updated} now={now} />
      )}
    </>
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
  if (!r) return { state: "empty" as const, value: "Not checked", detail: "Bigman checks daily while background checks run. Open to check now.", severity: null };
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

const NOTE_KEY = "bigman.background-explained";

function noteSeen(): boolean {
  try {
    return localStorage.getItem(NOTE_KEY) === "1";
  } catch {
    return false;
  }
}

/** Said once, on the first open: what runs on its own, with the switches for it. */
function BackgroundNote({ services }: { services: boolean }) {
  const [seen, setSeen] = useState(noteSeen);
  const prefs = usePreferences();
  if (seen) return null;
  const dismiss = () => {
    try {
      localStorage.setItem(NOTE_KEY, "1");
    } catch {
      // Without storage the note comes back next time; it still closes now.
    }
    setSeen(true);
    document.getElementById("life-list")?.focus();
  };
  return (
    <section aria-labelledby="background-note" className="flex flex-col gap-4 rounded-panel border border-rule bg-surface p-4">
      <div className="flex flex-col gap-1">
        <h2 id="background-note" className="m-0 text-body font-semibold text-ink">
          What Bigman does on its own
        </h2>
        <p className="m-0 max-w-[56ch] text-ink-muted">
          Background checks keep running after you close this window, until you log out
          {services ? ", and start again when you log in" : ""}.
        </p>
      </div>
      <div className="flex flex-col gap-1">
        <h3 className="m-0 text-body font-semibold text-ink">Always, reading only this computer</h3>
        <p className="m-0 max-w-[56ch] text-ink-muted">
          Activity notes your programs&apos; new connections, new listening programs and package changes. Nothing is
          sent anywhere.
        </p>
      </div>
      {services && (
        <div className="flex flex-col gap-1">
          <h3 className="m-0 text-body font-semibold text-ink">Because background services are installed</h3>
          <p className="m-0 max-w-[56ch] text-ink-muted">
            The canary and startup monitor runs, and ClamAV signatures download once a day.
          </p>
        </div>
      )}
      <div className="flex flex-col gap-2">
        <h3 className="m-0 text-body font-semibold text-ink">You can turn these off</h3>
        <AutomaticChecks disabled={false} hideLocked />
      </div>
      <p className="m-0 max-w-[56ch] text-small text-ink-muted">
        Findings appear in Activity, and as a desktop notification unless you change that in Setup › Notifications. Setup
        › Background checks can stop it all
        {services ? " except the monitor and signature download, which stop when you remove the background services" : ""}.
      </p>
      {prefs.data && (
        <div>
          <ActionButton onClick={dismiss}>Got it</ActionButton>
        </div>
      )}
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
  const openItems = useOpenItems();
  const doctor = useCheck();
  const open = useDrilldown((s) => s.open);
  const toast = useToasts((s) => s.push);
  const { range, setRange, openProtect } = useShell();
  const now = nowSeconds();

  const overviewRange: Range = range === "7d" ? "7d" : "24h";
  const rangeLabel = RANGES.find((r) => r.value === overviewRange)?.label ?? "Last 24 hours";
  const since = now - (RANGE_SECONDS[overviewRange] ?? 86_400);
  const events = useEvents(hourFloor(since));
  const disconnected = status.error instanceof DisconnectedError || events.error instanceof DisconnectedError;
  const tileState: TileState = disconnected ? "disconnected" : status.isPending ? "loading" : status.isError ? "incomplete" : "ready";
  const ready = tileState === "ready";
  const data = status.data;
  const tools = data ? readiness(data, now) : null;
  const scan = data?.last_scan ?? null;
  const lastUpdates = useHistory().data?.find((r) => r.kind === "Security updates");
  const updates = updatesTile(lastUpdates, now);
  const scanStatus = scan ? reportStatus(scan) : null;
  const scanSeverity = scan ? reportSeverity(scan) : null;
  const flagged = useFlaggedFiles(scan);
  const inRange = (events.data ?? []).filter((e) => e.at >= since);
  const byId = new Map(inRange.map((e) => [String(e.id), e]));
  const openKeys = new Set((openItems.data ?? []).map((i) => `${i.event.source}\0${i.event.key}`));
  // The store's counts carry repeats from before the range, so folding needs only the range.
  const entries = fold(inRange.map(eventOccurrence)).map((e) => {
    const event = byId.get(e.id);
    return { ...e, open: event !== undefined && openKeys.has(`${event.source}\0${event.key}`) };
  });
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
  // Where an entry to review is decided: its Protect view, at the thing itself.
  const decideAt = (place: DecisionPlace, key: string) => {
    openProtect(place, key);
    focusPage();
  };
  const openItem = (item: OpenItem) => {
    const place = placeOf(item);
    if (place && (item.decide === "mark_known" || item.decide === "approve" || item.decide === "leave_as_is")) {
      decideAt(place, detailKey(item));
    } else {
      open({ title: item.event.summary, content: <EventPanel event={item.event} onDecide={decideAt} /> });
    }
  };

  const runCheckup = () =>
    doctor.mutate({ type: "doctor" }, {
      onSuccess: (report) => {
        toast("Checkup finished.");
        open({ title: "Checkup", content: <ReportPanel report={report} now={nowSeconds()} /> });
      },
    });

  return (
    <>
      <PageHeader
        title="Overview"
        controls={<Select label="Time range" hideLabel value={overviewRange} options={RANGES} onChange={setRange} />}
        action={
          <ActionButton variant="primary" busy={doctor.isPending} disabled={disconnected} onClick={runCheckup}>
            Run checkup
          </ActionButton>
        }
      />
      <div className="flex flex-col gap-5 px-6 py-5">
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
        {doctor.isPending && (
          <ProgressRow
            label="Running the checkup"
            detail="Read-only: tools, signatures, canaries and listening programs."
            progress={null}
            onCancel={doctor.cancel}
          />
        )}
        {doctor.isError && <IncompleteNotice title="The checkup did not finish" errors={[doctor.error.message]} />}
        {data && openItems.data && <ResultLine items={openItems.data} status={data} now={now} onOpen={openItem} />}
        {openItems.isError && !disconnected && (
          <IncompleteNotice title="Entries to review could not be listed" errors={[openItems.error.message]} />
        )}

        <section aria-label="Status" className="grid grid-cols-2 gap-3 xl:grid-cols-4">
          <StatusTile
            label="Bigman's tools"
            state={tileState}
            value={tools?.value}
            detail={tools?.detail}
            onOpen={data ? () => open({ title: "Bigman's tools", content: <ToolsPanel status={data} now={now} /> }) : undefined}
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
          />
        </section>

        {ready && data && <BackgroundNote services={data.services && data.login.update !== "off"} />}

        <section aria-labelledby="life-list" className="flex flex-col gap-3">
          <h2 id="life-list" tabIndex={-1} className="m-0 text-body font-semibold text-ink">
            {rangeLabel}
          </h2>
          {disconnected ? (
            <p className="m-0 text-body text-ink-muted">Entries appear once background checks are running again.</p>
          ) : events.isPending ? (
            <Skeleton shape="rows" count={4} />
          ) : (
            <Timeline
              label={rangeLabel}
              entries={entries}
              now={now}
              height={560}
              onOpen={(entry) => {
                const event = byId.get(entry.id);
                if (event) open({ title: entry.summary, content: <EventPanel event={event} onDecide={decideAt} /> });
              }}
              empty={
                <>
                  <p className="m-0 max-w-[56ch]">
                    New connections, listeners, package installs and every check you run are entered here the first
                    time they are seen; repeats fold under them.
                  </p>
                  <ActionButton disabled={doctor.isPending} onClick={runCheckup}>
                    Run checkup
                  </ActionButton>
                </>
              }
            />
          )}
        </section>
      </div>
    </>
  );
}
