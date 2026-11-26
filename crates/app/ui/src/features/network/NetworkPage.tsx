import type { ColumnDef } from "@tanstack/react-table";
import { Check } from "lucide-react";
import { useMemo } from "react";
import {
  ActionButton,
  ago,
  CoverageList,
  DaemonGate,
  DataTable,
  Disclosure,
  EmptyState,
  FindingEvidence,
  FirstSeenMarker,
  IncompleteNotice,
  KeyValue,
  maxSeverity,
  nowSeconds,
  PageHeader,
  plural,
  ReviewBar,
  Select,
  SEVERITY_RANK,
  SeverityBadge,
  Skeleton,
  useDrilldown,
} from "@/design";
import { useDecisions, useNetwork, useOpenItems, useTraffic, type ConnectionRow, type Coverage, type ListenerRow } from "@/ipc";
import { useShell } from "@/shell/store";
import { RANGES } from "./throughput";
import { TRAFFIC_RANGES } from "./traffic";
import { Interfaces, RANGE_OPTIONS, TrafficByProgram } from "./TrafficSection";

/** Table wording for the daemon's reach sentence; the drill-down keeps the full one. */
const REACH_SHORT: Partial<Record<string, string>> = {
  "this computer only": "This computer",
  "one network interface": "One network",
  "every network interface": "Any network",
};
/** A connection or listener first seen this recently is marked as a first sighting. */
const RECENT = 86_400;

const program = (row: { socket: ListenerRow["socket"] }) =>
  row.socket.process?.name ?? (row.socket.uid === 0 ? "A system program (root)" : "A program run by another account");

/** The key the daemon files a listener's entries under: its program and where it listens. */
const listenerKey = (l: ListenerRow) => `listener:${program(l)}:${l.socket.local}`;

function FirstSeen({ at, now }: { at: number | null; now: number }) {
  if (at === null) return <span className="text-ink-muted">Not recorded</span>;
  return (
    <span className="inline-flex items-center gap-2">
      {now - at < RECENT && <FirstSeenMarker compact />}
      {ago(at, now)}
    </span>
  );
}

function connectionColumns(now: number): ColumnDef<ConnectionRow>[] {
  return [
    { id: "program", header: "Program", accessorFn: program, meta: { width: "11rem" } },
    { id: "remote", header: "Connected to", accessorFn: (c) => c.socket.remote ?? "", meta: { mono: true } },
    { accessorKey: "range", header: "Address range", meta: { mono: true, width: "10rem" } },
    {
      id: "first",
      header: "First seen",
      accessorFn: (c) => c.first_at ?? 0,
      cell: ({ row }) => <FirstSeen at={row.original.first_at} now={now} />,
      meta: { width: "10.5rem" },
    },
  ];
}

function listenerColumns(now: number, dealtWith: ReadonlySet<string>): ColumnDef<ListenerRow>[] {
  return [
    {
      id: "severity",
      header: "Severity",
      accessorFn: (l) => {
        const worst = maxSeverity(l.findings.map((f) => f.severity));
        return worst ? SEVERITY_RANK[worst] : -1;
      },
      cell: ({ row }) => {
        const worst = maxSeverity(row.original.findings.map((f) => f.severity));
        if (!worst) return <span className="text-ink-muted">No findings</span>;
        return (
          // On a narrow window "Dealt with" goes under the badge rather than taking the program's room.
          <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-0.5 py-1.5">
            <SeverityBadge severity={worst} />
            {/* Its rating stays; a recorded decision about it is said beside it. */}
            {dealtWith.has(listenerKey(row.original)) && (
              <span className="inline-flex items-center gap-1 text-small whitespace-nowrap text-ink-muted">
                <Check aria-hidden size={13} strokeWidth={2} />
                Dealt with
              </span>
            )}
          </span>
        );
      },
      // A share of the table, so a wide window keeps "Dealt with" beside the badge.
      meta: { width: "14%" },
    },
    // The program is what the row is about: it takes the room the others leave.
    { id: "program", header: "Program", accessorFn: program },
    { id: "local", header: "Listening on", accessorFn: (l) => l.socket.local, meta: { mono: true, width: "9rem" } },
    { id: "reach", header: "Reachable from", accessorFn: (l) => REACH_SHORT[l.reach] ?? l.reach, meta: { width: "8rem" } },
    {
      id: "first",
      header: "First seen",
      accessorFn: (l) => l.first_at ?? 0,
      cell: ({ row }) => <FirstSeen at={row.original.first_at} now={now} />,
      meta: { width: "9.5rem" },
    },
  ];
}

function ListenerPanel({ listener, now }: { listener: ListenerRow; now: number }) {
  const p = listener.socket.process;
  return (
    <div className="flex min-h-full flex-col gap-4">
      <KeyValue
        items={[
          { label: "Program", value: p ? `${p.name} (pid ${String(p.pid)})` : "Run by another user; the optional helper can name it" },
          ...(p?.exe ? [{ label: "Executable", value: p.exe, mono: true }] : []),
          { label: "Listening on", value: listener.socket.local, mono: true },
          { label: "Reachable from", value: listener.reach },
          { label: "First seen", value: listener.first_at === null ? "Not recorded" : ago(listener.first_at, now) },
        ]}
      />
      {listener.findings.length === 0 ? (
        <p className="m-0 max-w-[56ch] text-ink-muted">
          No listener rule applies to it: it is reachable from {listener.reach}, and it is not one of the services the rules name.
        </p>
      ) : (
        // Few findings per listener, each with its evidence and what to do, worst first.
        [...listener.findings]
          .sort((a, b) => SEVERITY_RANK[b.severity] - SEVERITY_RANK[a.severity])
          .map((f) => (
            <section key={f.rule} className="border-t border-rule pt-4">
              <FindingEvidence finding={f} />
            </section>
          ))
      )}
      {/* A listener with an entry to review is decided here, where it is listed. */}
      <ReviewBar source="listener" itemKey={listenerKey(listener)} rated={rated(listener)} />
    </div>
  );
}

const rated = (l: ListenerRow) => l.findings.some((f) => f.severity !== "info");

/**
 * The one sentence the eye lands on: how many listeners have an entry to
 * review (the same open items Overview counts), or that none does. Other
 * listeners a rule still rates are counted as rated and not waiting, which is
 * all that is certain: the table marks the ones a recorded decision covers.
 */
function ExposureLine({ listeners, onOpen }: { listeners: ListenerRow[]; onOpen: (l: ListenerRow) => void }) {
  const openItems = useOpenItems().data;
  const flagged = listeners.filter(rated);
  const openKeys = new Set((openItems ?? []).filter((i) => i.event.source === "listener").map((i) => i.event.key));
  const toReview = flagged.filter((l) => openKeys.has(listenerKey(l)));
  const others = flagged.length - toReview.length;
  const first = toReview[0];
  // Until the open items are in, nothing is claimed either way.
  if (!openItems) return null;
  if (!first) {
    return (
      <p className="m-0 flex items-center gap-2 text-body text-ink">
        {/* Calm green only beside the calm sentence: never beside programs a rule rates. */}
        {others === 0 && <span aria-hidden className="size-2 shrink-0 rounded-full bg-calm" />}
        {others > 0
          ? `Nothing here waits for review. ${plural(others, "listening program")} ${others === 1 ? "is" : "are"} rated Review or High.`
          : `No findings from the listener rules. ${plural(listeners.length, "program")} listening right now.`}
      </p>
    );
  }
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      <p className="m-0 text-body text-ink">
        <span className="font-semibold">Findings to review: {plural(toReview.length, "listening program")}.</span>
        {others > 0 && (
          <span className="text-ink-muted">
            {" "}
            {String(others)} more {others === 1 ? "is" : "are"} rated Review or High and {others === 1 ? "does" : "do"} not wait for review.
          </span>
        )}
      </p>
      {/* Not "Open … on port …", which reads as a statement that the port is open. */}
      <ActionButton variant="quiet" onClick={() => onOpen(first)}>
        Look at {program(first)} on port {first.socket.local.split(":").at(-1)}
      </ActionButton>
    </div>
  );
}

function ConnectionPanel({ connection, now }: { connection: ConnectionRow; now: number }) {
  const p = connection.socket.process;
  return (
    <div className="flex flex-col gap-4">
      <KeyValue
        items={[
          { label: "Program", value: p ? `${p.name} (pid ${String(p.pid)})` : "Unknown" },
          ...(p?.exe ? [{ label: "Executable", value: p.exe, mono: true }] : []),
          { label: "Connected to", value: connection.socket.remote ?? "", mono: true },
          { label: "From", value: connection.socket.local, mono: true },
          { label: "Address range", value: connection.range, mono: true },
          {
            label: "First seen",
            value: connection.first_at === null ? "Not recorded" : `${ago(connection.first_at, now)}, for this program and range`,
          },
        ]}
      />
      <p className="m-0 max-w-[56ch] text-ink-muted">
        Bigman notes the first time each program reaches an address range; that entry is in Activity. A connection is not a
        finding by itself.
      </p>
    </div>
  );
}

/** What both halves of the page could and could not read, as one list. */
function together(...parts: (Coverage | undefined)[]): Coverage {
  const all = parts.filter((c): c is Coverage => c !== undefined);
  return { checked: all.flatMap((c) => c.checked), skipped: all.flatMap((c) => c.skipped), notes: all.flatMap((c) => c.notes) };
}

const ROW = 36;
/** A table as tall as its rows, up to `most`: no empty frame under a short list. */
const fit = (rows: number, most: number) => Math.min(most, 34 + rows * ROW);

/**
 * What this computer is talking to. Right now: the programs accepting
 * connections, rated by the listener rules, and the connections your programs
 * hold open. Over the chosen range: how much each program moved, to where and
 * as what. The range only governs the second half, and each half says its time.
 */
export function NetworkPage() {
  const network = useNetwork();
  const { range, setRange } = useShell();
  const r = TRAFFIC_RANGES[range];
  // The same query the traffic section makes, so its coverage can join the page's one list.
  const traffic = useTraffic(r.seconds, r.points, r.reload * 1_000);
  const open = useDrilldown((s) => s.open);
  const now = nowSeconds();
  const connections = useMemo(() => connectionColumns(now), [now]);
  const decisions = useDecisions().data;
  const openItems = useOpenItems().data;
  // Listeners whose last recorded decision closed their entry, and which have not reopened since.
  const dealtWith = useMemo(() => {
    const open = new Set((openItems ?? []).filter((i) => i.event.source === "listener").map((i) => i.event.key));
    const last = new Map<string, boolean>();
    for (const d of decisions ?? []) for (const i of d.items) if (i.source === "listener" && !last.has(i.key)) last.set(i.key, !d.reopen);
    return new Set([...last].filter(([key, closed]) => closed && !open.has(key)).map(([key]) => key));
  }, [decisions, openItems]);
  const listeners = useMemo(() => listenerColumns(now, dealtWith), [now, dealtWith]);
  const data = network.data;
  const openListener = (l: ListenerRow) =>
    open({ title: `${program(l)} on port ${l.socket.local.split(":").at(-1) ?? ""}`, content: <ListenerPanel listener={l} now={now} /> });

  return (
    <>
      <PageHeader title="Network" controls={<Select label="Time range for traffic" hideLabel value={range} options={RANGE_OPTIONS} onChange={setRange} />} />
      <div className="flex flex-col gap-6 px-6 py-5">
        <DaemonGate>
          {data && <ExposureLine listeners={data.listeners} onOpen={openListener} />}
          {network.isError ? (
            <IncompleteNotice title="Connections could not be listed" errors={[network.error.message]} />
          ) : !data ? (
            <Skeleton shape="rows" count={6} />
          ) : (
            <section aria-labelledby="listeners" className="flex flex-col gap-3">
              <h2 id="listeners" className="m-0 text-body font-semibold text-ink">
                Listening right now
              </h2>
              {data.listeners.length === 0 ? (
                <EmptyState>No program is listening for connections.</EmptyState>
              ) : (
                <DataTable
                  label="Listening programs"
                  columns={listeners}
                  data={data.listeners}
                  getRowId={(l) => `${l.socket.local}-${String(l.socket.process?.pid ?? l.socket.uid)}`}
                  initialSorting={[{ id: "severity", desc: true }]}
                  onOpen={openListener}
                  // A row with "Dealt with" under its badge is taller; the frame still ends at the last row.
                  height={fit(data.listeners.length, 250) + 24 * Math.min(dealtWith.size, data.listeners.length)}
                />
              )}
              <Disclosure panel={false} summary={<span className="text-ink">Connections your programs have open right now ({String(data.connections.length)})</span>}>
                {data.connections.length === 0 ? (
                  <p className="m-0 text-ink-muted">None of your programs has a connection to another computer open right now.</p>
                ) : (
                  <DataTable
                    label="Your programs' connections"
                    columns={connections}
                    data={data.connections}
                    getRowId={(c) => `${String(c.socket.process?.pid ?? 0)}-${c.socket.local}-${c.socket.remote ?? ""}`}
                    initialSorting={[{ id: "first", desc: true }]}
                    onOpen={(c) => open({ title: `${program(c)} to ${c.socket.remote ?? ""}`, content: <ConnectionPanel connection={c} now={now} /> })}
                    height={fit(data.connections.length, 320)}
                  />
                )}
              </Disclosure>
            </section>
          )}

          <div className="flex flex-col gap-5 border-t border-rule pt-5">
            <TrafficByProgram range={range} />
            <Disclosure panel={false} summary={<span className="text-ink">All traffic, by network interface</span>}>
              <div className="flex flex-col gap-3">
                <p className="m-0 max-w-[56ch] text-small text-ink-muted">
                  Everything that crossed each interface in the {RANGES[range].label.toLowerCase()}, including UDP and anything Bigman cannot
                  match to a program.
                </p>
                <Interfaces range={range} />
              </div>
            </Disclosure>
          </div>

          {/* A traffic collector that cannot count says so in its own notice, above; it is not said twice. */}
          {(data ?? traffic.data) && <CoverageList coverage={together(data?.coverage, traffic.data?.programs.length ? traffic.data.coverage : undefined)} />}
        </DaemonGate>
      </div>
    </>
  );
}
