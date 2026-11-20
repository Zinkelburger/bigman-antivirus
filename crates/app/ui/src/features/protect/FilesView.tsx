// Protect > Files: the files a scan flagged, decided here (Quarantine…, or
// Restore… once quarantined), then the quarantine itself, a way to scan a
// folder now, and the scans so far. New downloads are scanned as they arrive;
// signatures are Bigman's own readiness and live in Setup.
import type { ColumnDef } from "@tanstack/react-table";
import { useState } from "react";
import {
  ActionButton,
  ActionDialog,
  ago,
  CheckStatus,
  DataTable,
  EmptyState,
  FlaggedFiles,
  heldIn,
  IncompleteNotice,
  KeyValue,
  nowSeconds,
  PathPicker,
  plural,
  ReportById,
  reportSeverity,
  reportStatus,
  SeverityBadge,
  signatureAge,
  Skeleton,
  useDrilldown,
  useNavigate,
} from "@/design";
import { desktopShell, useCheck, useHistory, useQuarantined, useReadiness, useScanItems, useStatus, type Quarantined, type Report } from "@/ipc";
import { useRequestedDetail } from "./store";

const scanColumns = (now: number): ColumnDef<Report>[] => [
  { id: "when", header: "When", accessorFn: (r) => r.created, cell: ({ row }) => ago(row.original.created, now), meta: { width: "9rem" } },
  { accessorKey: "subject", header: "Scanned", meta: { mono: true } },
  {
    id: "result",
    header: "Result",
    accessorFn: (r) => reportStatus(r),
    cell: ({ row }) => {
      const severity = reportSeverity(row.original);
      return severity && severity !== "info" ? <SeverityBadge severity={severity} /> : reportStatus(row.original);
    },
    meta: { width: "15rem" },
  },
];

const quarantineColumns = (now: number): ColumnDef<Quarantined>[] => [
  { accessorKey: "original", header: "Original location", meta: { mono: true } },
  { id: "when", header: "Quarantined", accessorFn: (q) => q.created, cell: ({ row }) => ago(row.original.created, now), meta: { width: "9rem" } },
  { id: "state", header: "Status", accessorFn: (q) => (q.restored ? "Restored" : "In quarantine"), meta: { width: "8rem" } },
];

/** One quarantined file, read live so the panel follows a restore. */
function QuarantinedDetail({ id }: { id: string }) {
  const item = useQuarantined().data?.find((q) => q.id === id);
  if (!item) return <Skeleton shape="rows" count={3} />;
  return (
    <div className="flex flex-col gap-4">
      <KeyValue
        items={[
          { label: "Original location", value: item.original, mono: true },
          { label: "SHA-256", value: item.hash, mono: true },
          { label: "Status", value: item.restored ? "Restored; the recovery copy is kept" : "In quarantine" },
        ]}
      />
      {!item.restored && (
        <>
          <p className="m-0 max-w-[56ch] text-ink-muted">
            Restoring writes the file back with permissions 0600 and never overwrites an existing file. A scan flagged it, so restore it only if
            you know why it matched.
          </p>
          <div>
            <ActionDialog action={{ kind: "restore", id: item.id }} label="Restore…" />
          </div>
        </>
      )}
    </div>
  );
}

/** The hero: what the last scan found, with its flagged files to decide on right here. */
function LastScan({ last, now }: { last: Report | undefined; now: number }) {
  const open = useDrilldown((s) => s.open);
  const openSetup = useNavigate((n) => n.openSetup);
  const readiness = useReadiness().data;
  const signatures = readiness?.signatures;
  const items = useScanItems(last?.id ?? null);
  const quarantine = useQuarantined();
  const flagged = (items.data ?? []).filter((item) => item.detected && !heldIn(quarantine.data, item)).length;
  const status = last ? reportStatus(last) : null;
  const severity = last ? reportSeverity(last) : null;
  const heading = !last
    ? "No scans yet"
    : status === "Findings to review" && flagged > 0
      ? `${plural(flagged, "file")} to review from the scan of ${last.subject}`
      : status === "Findings to review"
        ? `Every file flagged in the scan of ${last.subject} is in quarantine`
        : status === "Incomplete"
          ? `The last scan of ${last.subject} is incomplete`
          : `No findings from the last scan of ${last.subject}`;
  return (
    <section aria-labelledby="last-scan" className="flex flex-col gap-3 rounded-panel border border-rule bg-surface p-4">
      <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h2 id="last-scan" className="m-0 flex flex-wrap items-center gap-2 text-body font-semibold text-ink">
            {heading}
            {flagged > 0 && severity && severity !== "info" && <SeverityBadge severity={severity} />}
          </h2>
          <p className="m-0 text-small text-ink-muted">
            {last ? `Ran ${ago(last.created, now)}` : "New files in Downloads are scanned as they arrive, once ClamAV and its signatures are ready."}
            {signatures ? ` · Signatures ${signatureAge(signatures.updated, now)}` : " · No signatures yet"}
          </p>
        </div>
        <div className="flex gap-2">
          {last && <ActionButton onClick={() => open({ title: "File scan", content: <ReportById id={last.id} /> })}>Open the report</ActionButton>}
          {(!signatures || signatures.stale) && (
            <ActionButton variant="quiet" onClick={() => openSetup()}>
              Signatures in Setup
            </ActionButton>
          )}
        </div>
      </div>
    </section>
  );
}

export function FilesView() {
  const history = useHistory();
  const quarantine = useQuarantined();
  const status = useStatus();
  const scan = useCheck();
  const open = useDrilldown((s) => s.open);
  const [path, setPath] = useState<string | null>(null);
  // An entry to review lands here; the flagged files lead the view.
  useRequestedDetail("files", true, () => undefined);
  const now = nowSeconds();
  const target = path ?? status.data?.downloads ?? "";
  const scans = (history.data ?? []).filter((r) => r.kind === "File scan");
  const browse = async () => {
    const chosen = await desktopShell().choosePath("directory", "Choose a folder to scan");
    if (chosen) setPath(chosen);
  };
  if (history.isPending) return <Skeleton shape="rows" count={5} />;
  const held = (quarantine.data ?? []).filter((q) => !q.restored).length;
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-3">
        <LastScan last={scans[0]} now={now} />
        {/* Beside the result, not nested in it: each flagged file is its own panel with its decision. */}
        {scans[0] && <FlaggedFiles report={scans[0].id} />}
      </div>

      <section aria-labelledby="in-quarantine" className="flex flex-col gap-2">
        <h2 id="in-quarantine" className="m-0 text-body font-semibold text-ink">
          In quarantine{held ? ` (${String(held)})` : ""}
        </h2>
        {quarantine.isPending ? (
          <Skeleton shape="rows" count={2} />
        ) : quarantine.isError ? (
          <IncompleteNotice title="Quarantine could not be listed" errors={[quarantine.error.message]} />
        ) : quarantine.data.length ? (
          <>
            <p className="m-0 max-w-[56ch] text-small text-ink-muted">Recovery copies are private and cannot be run. Open one to restore it.</p>
            <DataTable
              label="Quarantined files"
              columns={quarantineColumns(now)}
              data={quarantine.data}
              getRowId={(q) => q.id}
              initialSorting={[{ id: "when", desc: true }]}
              onOpen={(item) => open({ title: "Quarantined file", content: <QuarantinedDetail id={item.id} /> })}
              height={Math.min(240, 34 + quarantine.data.length * 36)}
            />
          </>
        ) : (
          <EmptyState>Files you quarantine from a scan are kept here, with a recovery copy you can restore.</EmptyState>
        )}
      </section>

      <section aria-labelledby="scan-now" className="flex flex-col gap-3">
        <h2 id="scan-now" className="m-0 text-body font-semibold text-ink">
          Scan a folder now
        </h2>
        <p className="m-0 max-w-[56ch] text-small text-ink-muted">
          New files in Downloads are scanned as they arrive. Scan a folder here to check what is already in it. Private copies are scanned, so
          files are never changed, and nothing is removed without your say.
        </p>
        <PathPicker label="Folder or file to scan" value={target} onChange={setPath} onBrowse={() => void browse()} />
        <div>
          <ActionButton disabled={scan.isPending || !target} onClick={() => scan.mutate({ type: "scan", path: target })}>
            Scan with ClamAV
          </ActionButton>
        </div>
      </section>
      <CheckStatus check={scan} running={`Scanning ${target}`} detail="At most 2,000 files, 64 MiB each, 512 MiB in total." />

      <section aria-labelledby="recent-scans" className="flex flex-col gap-2">
        <h2 id="recent-scans" className="m-0 text-body font-semibold text-ink">
          Recent scans
        </h2>
        {scans.length ? (
          <DataTable
            label="Recent scans"
            columns={scanColumns(now)}
            data={scans}
            getRowId={(r) => r.id}
            initialSorting={[{ id: "when", desc: true }]}
            onOpen={(r) => open({ title: "File scan", content: <ReportById id={r.id} /> })}
            height={Math.min(300, 34 + scans.length * 36)}
          />
        ) : (
          <EmptyState>Each scan is listed here with what it found.</EmptyState>
        )}
      </section>
    </div>
  );
}
