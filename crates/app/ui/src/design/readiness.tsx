// Bigman's own readiness, in one place: what has to be true for Bigman to be
// fully working, read from the daemon's one Readiness answer. Setup lists every
// item as a checklist that can read complete; Overview shows only the steps a
// person still has to take, as one short guided sequence; the status strip and
// the Overview tile say how many are left and link to Setup. None of it is a
// finding about the computer, so none of it is ever given a severity.
import { useQueryClient } from "@tanstack/react-query";
import { useId } from "react";
import { useCheck, useHistory, usePolicy, useReadiness, type Readiness, type Report, type ScheduledCheck, type SourceStatus } from "@/ipc";
import { ActionDialog } from "./action";
import { ActionButton } from "./components/ActionButton";
import { SKIP_REASON } from "./components/CoverageList";
import { ago, formatDate, nowSeconds, plural, signatureAge } from "./format";
import { SourceRemedy } from "./source-gap";

/** What each check Bigman runs on its own does, and how often. */
const SCHEDULE: Record<string, { ran: string; every: string }> = {
  running: { ran: "Checked", every: "Bigman checks every ten minutes." },
  skills: { ran: "Checked", every: "Bigman looks for new and changed ones every two minutes." },
  hardening: { ran: "Checked", every: "Bigman checks every ten minutes." },
  updates: { ran: "Checked", every: "Bigman checks once a day and after package changes." },
  startup: { ran: "Compared", every: "Bigman compares them soon after one changes, after package changes and every six hours." },
  package_sources: { ran: "Read", every: "Bigman reads them once a day and after package changes." },
  signatures: { ran: "Downloaded", every: "Bigman downloads them once a day." },
};

/** The preference that turns a scheduled check off, as Setup names it. */
const SWITCH_OF: Partial<Record<string, string>> = {
  updates: "Check for security updates",
  signatures: "Update malware signatures",
};

export function scheduledCheck(readiness: Readiness | undefined, name: string): ScheduledCheck | undefined {
  return readiness?.checks.find((c) => c.name === name);
}

/**
 * "Checked 4 minutes ago. Bigman checks every ten minutes." with one quiet way
 * to run the check now. `ranAt` is the newest result this view shows, which a
 * check run from here can make newer than the schedule's last run.
 */
export function ScheduleLine({
  name,
  ranAt,
  busy = false,
  onCheck,
}: {
  name: string;
  ranAt?: number | null | undefined;
  busy?: boolean;
  onCheck?: (() => void) | undefined;
}) {
  const readiness = useReadiness().data;
  const check = scheduledCheck(readiness, name);
  const copy = SCHEDULE[name] ?? { ran: "Checked", every: "" };
  const last = Math.max(check?.last ?? 0, ranAt ?? 0) || null;
  const now = nowSeconds();
  const id = useId();
  const text = check?.off
    ? `${last ? `${copy.ran} ${ago(last, now)}. ` : ""}It no longer runs on its own: ${SWITCH_OF[name] ?? "this check"} is off in Setup › Settings.`
    : last
      ? `${copy.ran} ${ago(last, now)}. ${copy.every}`
      : `Not run yet. ${copy.every.replace(/\.$/, "")}, the first time within ten minutes of starting.`;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <span id={id} className="text-small text-ink-muted">
        {text}
      </span>
      {onCheck && (
        // Several checks on one view each have this button; its sentence says which.
        <ActionButton variant="quiet" busy={busy} onClick={onCheck} aria-describedby={id}>
          Check now
        </ActionButton>
      )}
    </div>
  );
}

export type ReadyId = "background" | "clamav" | "signatures" | "baseline" | "sources" | "sending" | "canaries" | "services" | "hook" | "guard" | "tools";

export interface ReadyItem {
  id: ReadyId;
  title: string;
  done: boolean;
  /** Counts towards "ready". Optional items are listed with their state and never block it. */
  required: boolean;
  /** A step the person takes (install, mark, join), as opposed to one Bigman finishes on its own. */
  step: boolean;
  /** The step as something to do, for Overview's guided sequence. */
  todo: string;
  /** What is missing while it is not done, as a plain fact. */
  pending: string;
}

const sourceGaps = (sources: readonly SourceStatus[]) => sources.filter((s) => !s.ok && !s.off && !s.name.startsWith("export_"));
const sinks = (sources: readonly SourceStatus[]) => sources.filter((s) => s.name.startsWith("export_") && !s.off);

/** The newest startup-file comparison, the list the first mark is made on. */
export function useLatestStartup(): Report | undefined {
  return useHistory().data?.find((r) => r.kind === "Persistence changes");
}

/** Every readiness item, required ones first, from the daemon's one answer. */
export function readinessItems(r: Readiness): ReadyItem[] {
  const signaturesOk = r.signatures !== null && !r.signatures.stale;
  const signaturesOff = scheduledCheck(r, "signatures")?.off ?? false;
  const gaps = sourceGaps(r.sources);
  const sending = sinks(r.sources);
  const items: ReadyItem[] = [
    { id: "background", title: "Background checks are running", done: true, required: true, step: false, todo: "Start background checks", pending: "Background checks are not running" },
    { id: "clamav", title: "ClamAV is installed", done: r.clamav, required: true, step: !r.clamav, todo: "Install ClamAV", pending: "ClamAV is not installed" },
    {
      id: "signatures",
      title: "Malware signatures are up to date",
      done: signaturesOk,
      required: true,
      // Bigman downloads them itself; only a switched-off download is a step.
      step: !signaturesOk && r.clamav && signaturesOff,
      todo: "Download malware signatures",
      pending: r.signatures === null ? "Malware signatures are not downloaded yet" : "Malware signatures are out of date",
    },
    {
      id: "baseline",
      title: "You recognise your startup files",
      done: r.baseline !== null,
      required: true,
      step: r.baseline === null,
      todo: "Look through your startup files",
      pending: "Nobody has looked through the startup files yet",
    },
    {
      id: "sources",
      title: "Bigman can read everything it checks",
      done: gaps.length === 0,
      required: true,
      step: gaps.some((g) => g.name === "denials" && g.why === "permission_denied"),
      todo: "Let Bigman read SELinux and AppArmor denials",
      pending: gaps.length === 1 ? `${gaps[0]?.label ?? "One source"} cannot be read` : `${String(gaps.length)} of the things Bigman checks cannot be read`,
    },
  ];
  if (sending.length > 0) {
    items.push({ id: "sending", title: "Records are being written for your log collector", done: sending.every((s) => s.ok), required: true, step: false, todo: "", pending: "Records are not reaching your log collector" });
  }
  if (r.monitor_expected) {
    items.push({ id: "canaries", title: "Canary files are watched", done: r.monitor, required: true, step: !r.monitor, todo: "Start watching your canary files again", pending: "Canary files are not being watched" });
  }
  const installed = r.tools.filter((t) => t.installed).length;
  items.push(
    { id: "services", title: "Bigman starts when you log in", done: r.services, required: false, step: false, todo: "", pending: "" },
    { id: "guard", title: "npm, pip and cargo packages are checked before an install", done: r.package_guard, required: false, step: false, todo: "", pending: "" },
    { id: "hook", title: "Package changes are shown before they run", done: r.receipt_hook, required: false, step: false, todo: "", pending: "" },
    {
      id: "tools",
      title: `Optional tools: ${String(installed)} of ${String(r.tools.length)} installed`,
      done: installed === r.tools.length,
      required: false,
      step: false,
      todo: "",
      pending: "",
    },
  );
  return items;
}

/**
 * Who starts bigmand at login: an administrator for every account, you, or
 * nobody; and whose unit files are used.
 */
export function loginText(login: Readiness["login"]): string {
  const own =
    login.packaged && login.own_units
      ? " Your own unit files in ~/.config/systemd/user are used instead of the ones the Bigman package installed; Install again replaces them."
      : "";
  if (login.daemon === "everyone") {
    return `Your organization's administrator starts background checks, including the canary and startup monitor if it is on, for every account on this computer when it logs in. Only an administrator can turn that off; Stop background checks stops them until your next login.${own}`;
  }
  if (login.daemon === "you") {
    return `On: background checks, including the canary and startup monitor if it is on, start when you log in${login.update === "off" ? " (canary setup turned that on)" : ""}. They follow your login session; nothing system-wide is enabled.${own}`;
  }
  return `Off: background checks start when you first open Bigman after logging in. Installing the services makes them, including the canary and startup monitor if it is on, start when you log in; nothing system-wide is enabled.${login.packaged ? " Bigman turns on the units its package installed." : ""}${own}`;
}

/** Who downloads malware signatures, and when: one schedule, bigmand's. */
export const SIGNATURE_SCHEDULE =
  "Malware signatures are downloaded once a day by bigmand while it runs, when Update malware signatures is on. The services add a daily timer for days bigmand did not run; it follows the same setting and never downloads twice in a day.";

/** How many required items are not done yet. */
export function readinessLeft(r: Readiness): number {
  return readinessItems(r).filter((i) => i.required && !i.done).length;
}

/** Where a readiness item's action takes the person. */
export interface ReadyNavigation {
  /** Opens a Protect sub-view: "startup" or "canaries". */
  openProtect?: ((view: "startup" | "canaries") => void) | undefined;
}

/**
 * What one item says and the one thing to do about it. `brief` for Overview's
 * guided steps: a sentence and an action, no lists.
 */
export function ReadyDetail({ item, readiness, brief = false, go }: { item: ReadyItem; readiness: Readiness; brief?: boolean; go: ReadyNavigation }) {
  const now = nowSeconds();
  const latest = useLatestStartup();
  const policy = usePolicy().data;
  const managed = policy?.managed ?? false;
  const who = policy?.contact.name ?? "whoever looks after this computer";
  const update = useCheck();
  const compare = useCheck();
  const client = useQueryClient();
  const p = (text: React.ReactNode) => <p className="m-0 max-w-[56ch] text-ink-muted">{text}</p>;
  const row = (...children: React.ReactNode[]) => <div className="flex flex-wrap items-center gap-2">{children}</div>;
  switch (item.id) {
    case "background":
      return p("bigmand runs as you, without administrator rights, and keeps running after you close this window until you log out.");
    case "clamav":
      if (item.done) return p("File scans and the Downloads watch match files against known-malware signatures with it.");
      return (
        <>
          {p(
            `File scans and the Downloads watch need it to match files against known malware. Installing asks for an administrator's password${managed ? `; your organization may install it for you, so you can also ask ${who}` : ""}.`,
          )}
          {row(<ActionDialog key="install" action={{ kind: "install_tool", tool: "clamav" }} label="Install ClamAV…" variant={managed ? "secondary" : "primary"} />)}
        </>
      );
    case "signatures": {
      const s = readiness.signatures;
      const off = scheduledCheck(readiness, "signatures")?.off ?? false;
      const failed = readiness.sources.find((x) => x.name === "signatures" && !x.ok);
      const downloadNow = (
        <ActionButton
          key="now"
          variant="quiet"
          busy={update.isPending}
          onClick={() => update.mutate({ type: "update_signatures" }, { onSettled: () => void client.invalidateQueries({ queryKey: ["readiness"] }) })}
        >
          Download now
        </ActionButton>
      );
      if (!readiness.clamav) return p("They come once ClamAV is installed.");
      if (item.done && s) return p(`From ${signatureAge(s.updated, now).replace(/^from /, "")}. ${off ? "Downloading them is off in Settings." : "Bigman downloads them once a day."}`);
      if (off) {
        return (
          <>
            {p(`${s ? `They are ${signatureAge(s.updated, now).replace(/^from /, "")}` : "There are none yet"}, and downloading them is off in Settings (Update malware signatures).`)}
            {row(downloadNow)}
          </>
        );
      }
      return (
        <>
          {p(
            failed
              ? `${s ? `They are ${signatureAge(s.updated, now).replace(/^from /, "")}.` : "There are none yet."} The last download did not finish (${SKIP_REASON[failed.why ?? "failed"].toLowerCase()}); Bigman tries again within the hour.`
              : "Bigman downloads them on its own within a few minutes, then once a day.",
          )}
          {!brief && failed?.detail && <p className="m-0 max-w-[56ch] whitespace-pre-wrap break-all font-mono text-small text-ink-muted">{failed.detail}</p>}
          {row(downloadNow)}
        </>
      );
    }
    case "baseline":
      if (item.done && readiness.baseline !== null) {
        return p(`You said you recognise them on ${formatDate(readiness.baseline)}. Bigman compares them with that list soon after one changes, and lists only what is different.`);
      }
      if (!latest) {
        return (
          <>
            {p("These are the files that start programs or decide how you log in. Bigman lists them within ten minutes of starting; then you look through the list and say whether you recognise it.")}
            {row(
              <ActionButton key="compare" busy={compare.isPending} onClick={() => compare.mutate({ type: "changes" })}>
                List them now
              </ActionButton>,
            )}
          </>
        );
      }
      return (
        <>
          {p(
            brief
              ? `Bigman listed ${plural(latest.summary?.findings ?? latest.findings.length, "file")} that start programs or decide how you log in. Only you can say you recognise them.`
              : `Bigman listed ${plural(latest.summary?.findings ?? latest.findings.length, "startup entry")} ${ago(latest.created, now)}: the files that start programs or decide how you log in. Look through them and say you recognise them; later comparisons then show only what changes. Only you can do this: Bigman never decides it for you.`,
          )}
          {go.openProtect && row(
            <ActionButton key="open" variant="primary" onClick={() => go.openProtect?.("startup")}>
              Look through the list
            </ActionButton>,
          )}
        </>
      );
    case "sources": {
      const gaps = sourceGaps(readiness.sources);
      if (item.done) return p(`Bigman reads all ${String(readiness.sources.filter((s) => !s.name.startsWith("export_") && !s.off).length)} of the things it checks that are on, as you, without administrator access.`);
      return (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {gaps.map((g) => (
            <li key={g.name} className="flex flex-col gap-1">
              <span className="text-ink">
                {g.label}
                <span className="text-ink-muted"> · not collected ({SKIP_REASON[g.why ?? "failed"].toLowerCase()})</span>
              </span>
              {!brief && g.detail && <span className="max-w-[56ch] text-small text-ink-muted">{g.detail}</span>}
              <div>
                <SourceRemedy source={g} />
              </div>
            </li>
          ))}
        </ul>
      );
    }
    case "sending": {
      const s = sinks(readiness.sources);
      return p(
        item.done
          ? `Each record is written on this computer to ${s.map((x) => (x.name === "export_journald" ? "the system journal" : "a file")).join(" and ")}, where your organization's log collector picks it up.`
          : "Records cannot be written right now; they wait and are written once it works again. What leaves this computer has the error.",
      );
    }
    case "canaries":
      return (
        <>
          {p(item.done ? "The canary monitor runs inside bigmand and notices any read of your decoy files." : "The canary monitor is not running, so reads of your decoy files are not noticed.")}
          {!item.done && go.openProtect && row(
            <ActionButton key="canaries" onClick={() => go.openProtect?.("canaries")}>
              Open Canaries
            </ActionButton>,
          )}
        </>
      );
    case "services": {
      const login = readiness.login;
      const own = login.packaged && login.own_units;
      return (
        <>
          {p(loginText(login))}
          {p(SIGNATURE_SCHEDULE)}
          {login.daemon === "everyone"
            ? // An administrator's choice for every account: state, not a step.
              null
            : row(
                login.daemon !== "off" && login.update !== "off" ? (
                  <ActionDialog key="remove" action={{ kind: "services", remove: true }} label="Remove services…" variant="quiet" />
                ) : (
                  <ActionDialog key="install" action={{ kind: "services", remove: false }} label="Install services…" />
                ),
                own && login.daemon !== "off" ? <ActionDialog key="again" action={{ kind: "services", remove: false }} label="Install again…" variant="quiet" /> : null,
              )}
        </>
      );
    }
    case "guard":
      return (
        <>
          {p(
            item.done
              ? "On, in the terminals you open: Bigman looks up what would be installed in the public list of malicious packages, and stops the command only when something is on it."
              : "What you install is looked up in public lists of malicious packages afterwards. With one line in your shell's startup file, npm, pip, cargo and the like ask Bigman before they install, so a listed package never runs. If Bigman has no answer, the command runs as always.",
          )}
          {row(
            item.done ? (
              <ActionDialog key="off" action={{ kind: "package_guard", remove: true }} label="Turn off…" variant="quiet" />
            ) : (
              <ActionDialog key="on" action={{ kind: "package_guard", remove: false }} label="Turn on…" />
            ),
          )}
        </>
      );
    case "hook":
      if (!item.done && readiness.receipt_hook_unavailable) {
        // Offered only where it can be made: say why instead of a button that fails.
        return (
          <>
            {p("Every transaction already gets a receipt afterwards. With this hook your package manager would also show it here before anything is installed, but it cannot be turned on here.")}
            <p className="m-0 max-w-[56ch] text-ink-muted">{readiness.receipt_hook_unavailable}</p>
          </>
        );
      }
      return (
        <>
          {p(
            item.done
              ? "On: your package manager shows each transaction here first, with Continue and Abort, and goes ahead on its own after a minute."
              : "Every transaction already gets a receipt afterwards. With this hook your package manager also shows it here before anything is installed. Needs Bigman installed system-wide and an administrator's password.",
          )}
          {row(
            item.done ? (
              <ActionDialog key="off" action={{ kind: "receipt_hook", remove: true }} label="Turn off…" variant="quiet" />
            ) : (
              <ActionDialog key="on" action={{ kind: "receipt_hook", remove: false }} label="Turn on…" />
            ),
          )}
        </>
      );
    case "tools":
      return (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {readiness.tools.map((t) => (
            <li key={t.id} className="flex min-h-8 flex-wrap items-center justify-between gap-x-4 gap-y-1">
              <span className="min-w-0">
                <span id={`tool-${t.id}`} className="font-semibold text-ink">
                  {t.label}
                </span>
                <span className="text-ink-muted"> · {t.purpose}</span>
              </span>
              {t.installed ? (
                <span className="text-small text-ink-muted">Installed</span>
              ) : (
                <ActionDialog action={{ kind: "install_tool", tool: t.id }} label="Install…" variant="quiet" describedBy={`tool-${t.id}`} />
              )}
            </li>
          ))}
        </ul>
      );
  }
}
