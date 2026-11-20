// Protect > Startup files: the files that start programs or decide how you log
// in, compared on a schedule with the list you said you recognise. The first list
// is yours to look through and mark; Bigman never marks it for you. After
// that, only what changes is listed here.
import {
  ActionDialog,
  CoverageList,
  Disclosure,
  formatDate,
  IncompleteNotice,
  nowSeconds,
  plural,
  ReportPanel,
  reportStatus,
  ScheduleLine,
  Skeleton,
  StatusLine,
} from "@/design";
import { useCheck, useHistory, useReadiness, useReport, type Report } from "@/ipc";
import { useRequestedDetail } from "./store";

const KIND = "Persistence changes";

/** The newest comparison, from a check run here or from history. */
function useLatest(check: ReturnType<typeof useCheck>): Report | undefined {
  const last = useHistory().data?.find((r) => r.kind === KIND);
  const fresh = check.data?.kind === KIND ? check.data : undefined;
  if (fresh && (!last || fresh.created >= last.created)) return fresh;
  return last;
}

const WHAT = (
  <>
    systemd units, autostart entries, shell profiles, cron, PAM, the loader, SSH, D-Bus services and more. Each change is checked against
    the package that installed the file. The list you recognise records what was there; it does not say those entries are trustworthy.
  </>
);

export function StartupView() {
  const check = useCheck();
  const latest = useLatest(check);
  const full = useReport(latest?.id ?? null);
  const baseline = useReadiness().data?.baseline ?? null;
  // An entry to review lands here; the list and its decision lead the view.
  useRequestedDetail("startup", true, () => undefined);
  const now = nowSeconds();
  const recheck = () => check.mutate({ type: "changes" });
  const schedule = <ScheduleLine name="startup" ranAt={latest?.created} busy={check.isPending} onCheck={recheck} />;
  if (!latest) {
    return (
      <div className="flex flex-col gap-4">
        <h2 className="m-0 text-body font-semibold text-ink">Bigman has not listed your startup files yet</h2>
        <p className="m-0 max-w-[56ch] text-ink-muted">These are the files that start programs or decide how you log in: {WHAT}</p>
        {schedule}
        {check.error && <IncompleteNotice title="The comparison did not finish" errors={[check.error.message]} />}
      </div>
    );
  }
  const report = full.data;
  const rated = latest.summary?.to_review ?? latest.findings.filter((f) => f.severity !== "info").length;
  const count = latest.summary?.findings ?? latest.findings.length;
  const first = baseline === null;
  const status = reportStatus(latest);
  const heading = first
    ? `Look through your ${plural(count, "startup entry")}, then say whether you recognise them`
    : status === "Incomplete"
      ? "The last comparison is incomplete"
      : rated
        ? `${plural(rated, "change")} to review since you recognised the startup files`
        : count
          ? `${plural(count, "change")} since you recognised the startup files, each one explained by a package`
          : null;
  return (
    <div className="flex flex-col gap-4">
      {heading ? (
        <h2 className="m-0 text-body font-semibold text-ink">{heading}</h2>
      ) : (
        <StatusLine ranAt={latest.created} now={now} />
      )}
      <p className="m-0 max-w-[56ch] text-ink-muted">
        {first
          ? `Bigman recorded these files on its own. Look through them for anything you do not recognise, such as a program started from your home folder, Downloads or /tmp, or an SSH key you did not add. Recognising them is your decision: later comparisons then list only what changes.`
          : `You said you recognise them on ${formatDate(baseline)}. Bigman compares the files with that list and lists only what changed.`}
      </p>
      <div className="flex flex-wrap items-center justify-between gap-3">
        {schedule}
        {!first && <ActionDialog action={{ kind: "restore_previous_baseline" }} label="Take back…" variant="quiet" />}
      </div>
      {check.error && <IncompleteNotice title="The comparison did not finish" errors={[check.error.message]} />}
      {report ? (
        // The full list, its findings first, and the "I recognise these…" that decides it.
        (heading !== null || report.errors.length > 0) && (
          // The list has its own frame; the section around it has none, so nothing is boxed twice.
          <section aria-label="The comparison">
            <ReportPanel report={report} now={now} inline subjectShown />
          </section>
        )
      ) : full.isError ? (
        <IncompleteNotice title="This comparison is not available" errors={[full.error.message]} />
      ) : (
        <Skeleton shape="rows" count={5} />
      )}
      <div className="max-w-[56ch] text-small text-ink-muted">
        <Disclosure panel={false} summary="What Bigman compares">
          <p className="m-0">Files that start programs or decide how you log in: {WHAT}</p>
          {report && heading === null && <CoverageList coverage={report.coverage} errors={report.errors} />}
        </Disclosure>
      </div>
    </div>
  );
}
