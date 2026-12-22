import { ChevronRight, Circle, CircleCheck, Dot, Lock } from "lucide-react";
import { useState, type ReactNode } from "react";
import {
  ActionButton,
  ActionDialog,
  applyTheme,
  AutomaticChecks,
  Disclosure,
  IncompleteNotice,
  LOCKED_NOTE,
  PageHeader,
  plural,
  PreviewDialog,
  readinessItems,
  ReadyDetail,
  SegmentedTabs,
  Select,
  Skeleton,
  storedTheme,
  nowSeconds,
  TextField,
  Toggle,
  ago,
  formatTime,
  SKIP_REASON,
  SWITCHES,
  type ThemeChoice,
} from "@/design";
import { useQueryClient } from "@tanstack/react-query";
import {
  desktopShell,
  DisconnectedError,
  useHealth,
  useNotifications,
  useSetNotifications,
  useSetUsageLog,
  useUsageLog,
  useExport,
  useLocked,
  usePolicy,
  useReadiness,
  useSources,
  type ExportSettings,
  type NotificationSettings,
  type PolicyError,
  type SourceStatus,
} from "@/ipc";
import { useShell, type SetupView } from "@/shell/store";

/**
 * One line of the checklist. `done` is true or false for steps that can be
 * completed; null for settings and information, which get a neutral marker.
 * An item that is done folds to its title: what is left is what the page is
 * for, and the detail of what already works is one click away.
 */
function Item({ title, done, folded = false, children }: { title: string; done: boolean | null; folded?: boolean; children: ReactNode }) {
  const Mark = done === null ? Dot : done ? CircleCheck : Circle;
  const mark = <Mark aria-hidden size={18} className={`shrink-0 ${done ? "text-ink" : "text-ink-muted"}`} />;
  const heading = (
    <h3 className="m-0 text-body font-semibold text-ink">
      {title}
      {done !== null && <span className="sr-only">{done ? " (done)" : " (not done)"}</span>}
    </h3>
  );
  if (folded) {
    return (
      <li className="border-b border-rule last:border-b-0">
        <details className="group">
          <summary className="flex min-h-11 cursor-pointer list-none items-center gap-3 rounded-control py-2 hover:bg-ground [&::-webkit-details-marker]:hidden">
            {mark}
            {heading}
            <ChevronRight aria-hidden size={14} className="ml-auto shrink-0 text-ink-muted transition-transform group-open:rotate-90 motion-reduce:transition-none" />
          </summary>
          <div className="flex flex-col gap-2 pb-4 pl-[2.125rem]">{children}</div>
        </details>
      </li>
    );
  }
  return (
    <li className="grid grid-cols-[1.125rem_minmax(0,1fr)] gap-x-3 border-b border-rule py-4 last:border-b-0">
      <span className="mt-0.5">{mark}</span>
      <div className="flex min-w-0 flex-col gap-2">
        {heading}
        {children}
      </div>
    </li>
  );
}

const THEMES: readonly { value: ThemeChoice; label: string }[] = [
  { value: "system", label: "Follow the system" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

const CATEGORIES: readonly { key: keyof Omit<NotificationSettings, "paused_until">; label: string; description: string }[] = [
  { key: "findings", label: "Important findings", description: "A malware match, an installed package or extension known to be malicious, an opened decoy file, a new SSH key that can log in, or a container control port open to the network." },
  { key: "minor_findings", label: "Other findings", description: "Everything else rated Review or High. These can wait in Activity." },
  { key: "new_connections", label: "New connections", description: "A program going online for the first time, or reaching a new address range." },
  { key: "new_listeners", label: "New listening programs", description: "A program starting to accept connections." },
  { key: "packages", label: "Package changes", description: "Installs, updates and removals." },
  { key: "denials", label: "Denials", description: "SELinux or AppArmor stopping a program." },
];

/** Which live source feeds each notification category. */
const SOURCE_OF: Partial<Record<string, string>> = {
  denials: "denials",
  packages: "packages",
  new_connections: "connections",
  new_listeners: "listeners",
};

function Notifications({ disabled }: { disabled: boolean }) {
  const settings = useNotifications();
  const sources = useSources();
  const locked = useLocked();
  // A category whose source cannot read would never notify; say so beside its switch.
  const blind = new Map((sources.data ?? []).filter((s) => !s.ok).map((s) => [s.name, s.label]));
  const save = useSetNotifications();
  const now = nowSeconds();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (settings.isPending || locked === null) return <Skeleton shape="rows" count={3} />;
  if (settings.isError) return <IncompleteNotice title="Notification settings could not be loaded" errors={[settings.error.message]} />;
  const current = settings.data;
  const paused = current.paused_until !== null && current.paused_until > now;
  return (
    <div className="flex flex-col gap-3">
      {paused && current.paused_until !== null && (
        <div className="flex flex-wrap items-center gap-3">
          <p className="m-0 text-ink">Paused until {formatTime(current.paused_until)}.</p>
          <ActionButton variant="quiet" onClick={() => save.mutate({ ...current, paused_until: null })}>
            Resume now
          </ActionButton>
        </div>
      )}
      {CATEGORIES.map((c) => (
        <Toggle
          key={c.key}
          label={c.label}
          description={blind.has(SOURCE_OF[c.key] ?? "") ? `${c.description} Not collected right now; see What is collected.` : c.description}
          checked={current[c.key]}
          disabled={save.isPending}
          lockedBy={locked.has(`notifications.${c.key}`) ? LOCKED_NOTE : undefined}
          onChange={(checked) => save.mutate({ ...current, [c.key]: checked })}
        />
      ))}
      {save.isError && <IncompleteNotice title="The change was not saved" errors={[save.error.message]} />}
    </div>
  );
}

function UsageLogSwitch({ disabled }: { disabled: boolean }) {
  const log = useUsageLog();
  const save = useSetUsageLog();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (log.isPending) return <Skeleton shape="rows" count={1} />;
  if (log.isError) return <IncompleteNotice title="The usage log setting could not be loaded" errors={[log.error.message]} />;
  return (
    <div className="flex flex-col gap-3">
      <Toggle label="Keep a usage log" description={log.data.path} checked={log.data.on} disabled={save.isPending} onChange={(on) => save.mutate(on)} />
      {save.isError && <IncompleteNotice title="The change was not saved" errors={[save.error.message]} />}
    </div>
  );
}

const SENT: Record<ExportSettings["min_severity"], string> = {
  info: "every Activity entry",
  review: "each Activity entry rated Review or High",
  high: "each Activity entry rated High",
};

function every(seconds: number): string {
  if (seconds % 3_600 === 0) return seconds === 3_600 ? "every hour" : `every ${String(seconds / 3_600)} hours`;
  if (seconds % 60 === 0) return seconds === 60 ? "every minute" : `every ${String(seconds / 60)} minutes`;
  return `every ${String(seconds)} seconds`;
}

/** The export settings a policy can fix, as Setup names them. */
const EXPORT_LOCKS: Record<string, string> = {
  "export.journald": "sending to the system journal",
  "export.file": "the file",
  "export.min_severity": "which entries are sent",
  "export.evidence": "whether evidence is included",
  "export.heartbeat_secs": "how often the heartbeat goes",
};

function joined(words: string[]): string {
  return words.length < 2 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1] ?? ""}`;
}

/** The export settings `next` would change that the policy fixes. */
function lockedChange(locked: ReadonlySet<string>, current: ExportSettings, next: ExportSettings): boolean {
  return (Object.keys(current) as (keyof ExportSettings)[]).some((k) => current[k] !== next[k] && locked.has(`export.${k}`));
}

const places = (settings: ExportSettings) => [settings.journald ? "the system journal" : null, settings.file].filter((p): p is string => p !== null).join(" and ");

/**
 * Exactly what is written for a log collector while sending is on, one kind
 * of record to a line, and what never is. It follows the exporter's own
 * account (core's export preview: OTHER_RECORDS, ON_EVERY_RECORD,
 * IN_EACH_HEARTBEAT, contents). The same list is shown to someone who turned
 * sending on themselves and to an employee whose organization did.
 */
function WhatIsSent({ settings }: { settings: ExportSettings }) {
  return (
    <div className="flex max-w-[56ch] flex-col gap-2">
      <ul className="m-0 flex list-disc flex-col gap-1 pl-5 text-ink">
        <li>
          {SENT[settings.min_severity].replace(/^./, (c) => c.toUpperCase())}
          {settings.evidence === "none"
            ? ", without its evidence. Its one-line summary can still contain file paths (and so user and project names), program names, network and web addresses and package names."
            : ", with its evidence, up to 8 KiB each: file paths (and so user and project names), file hashes, program names and command lines, network and web addresses, package names, and the lines of scripts, launchers and configuration files Bigman flagged. Passwords, tokens and keys Bigman recognises are replaced by a marker first."}
        </li>
        <li>What you decide about an entry that is sent: closing it or taking that back, with which choice, your account name and the entry&apos;s sentence.</li>
        <li>
          Each change to a setting or to your organization&apos;s policy: the setting, its old and new value, and whether you, the policy or Bigman
          made it.
        </li>
        <li>Bigman starting and stopping, with when and how it last stopped, and a check or a destination that stops or starts working.</li>
        <li>
          A heartbeat {every(settings.heartbeat_secs)}: that Bigman is running and for how long, which checks are on and working, these settings,
          the newest entry&apos;s number, and which policy is in force.
        </li>
      </ul>
      <p className="m-0 text-ink-muted">
        Every record carries this computer&apos;s hostname and an ID derived from its machine ID (never the machine ID itself), your account name
        and user ID, Bigman&apos;s version, and a random ID for Bigman&apos;s data here. Whole files and Bigman&apos;s reports are not sent. Records
        are written to {places(settings)} on this computer, where a log collector picks them up; Bigman itself connects to nothing.
      </p>
    </div>
  );
}

/** Whether anything goes to a log collector, where, and the previewed way to change it. */
function Export({ disabled, listedAbove }: { disabled: boolean; listedAbove: boolean }) {
  const state = useExport();
  const locked = useLocked();
  const now = nowSeconds();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (state.isPending || locked === null) return <Skeleton shape="rows" count={2} />;
  if (state.isError) return <IncompleteNotice title="Sending settings could not be loaded" errors={[state.error.message]} />;
  const { settings, sinks, default_file } = state.data;
  const on = sinks.length > 0;
  const fixed = Object.keys(EXPORT_LOCKS).filter((k) => locked.has(k));
  const offer = (next: ExportSettings) => ({ action: { kind: "export" as const, settings: next }, disabled: lockedChange(locked, settings, next) });
  const journal = offer({ ...settings, journald: true });
  const file = offer({ ...settings, file: default_file });
  const off = offer({ ...settings, journald: false, file: null });
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 max-w-[56ch] font-semibold text-ink">{on ? `On: records are written to ${places(settings)}.` : "Off: Bigman sends nothing off this computer."}</p>
      {/* Under a policy the list is in the organization's section, just above; it is not said twice. */}
      {on && (listedAbove ? <p className="m-0 max-w-[56ch] text-ink-muted">What is sent is listed above.</p> : <WhatIsSent settings={settings} />)}
      {on && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {sinks.map((sink) => (
            <li key={sink.name} className="flex min-w-0 flex-col">
              <span>
                <span className="font-semibold text-ink">{sink.name === "journald" ? "System journal" : "File"}</span>
                <span className="text-ink-muted">
                  {" · "}
                  {sink.ok ? (sink.last_sent === null ? "starting" : `last record ${ago(sink.last_sent, now)}`) : "not sending; records wait and are retried"}
                </span>
              </span>
              <span className="break-all font-mono text-small text-ink-muted">{sink.target}</span>
              {!sink.ok && sink.last_error && <span className="max-w-[56ch] text-small text-ink-muted">{sink.last_error}</span>}
            </li>
          ))}
        </ul>
      )}
      {fixed.length > 0 && (
        <p className="m-0 flex max-w-[56ch] items-start gap-1 text-small text-ink">
          <Lock aria-hidden size={13} strokeWidth={2} className="mt-0.5 shrink-0" />
          <span>
            {LOCKED_NOTE}: {joined(fixed.map((k) => EXPORT_LOCKS[k] ?? k))}.
          </span>
        </p>
      )}
      {/* A change the organization decided is not offered; what it decided is said above. */}
      <div className="flex flex-wrap gap-2">
        {!settings.journald && !journal.disabled && (
          <ActionDialog {...journal} label={on ? "Also send to the system journal…" : "Send to the system journal…"} />
        )}
        {settings.file === null && !file.disabled && <ActionDialog {...file} label={on ? "Also write a file…" : "Write to a file…"} variant="quiet" />}
        {on && !off.disabled && <ActionDialog {...off} label="Turn off…" variant="quiet" />}
      </div>
    </div>
  );
}

const NOT_USED: Record<PolicyError, string> = {
  symlink: "it is a symbolic link",
  untrusted: "someone other than root could change it",
  unreadable: "it cannot be read",
  invalid: "it is not valid TOML",
};

/** Plain words for the switches a policy keeps on and off, from `labels` (key → label). */
function keptSentence(locks: Record<string, unknown>, group: string, labels: readonly { key: string; label: string }[], what: string): string | null {
  const kept = (value: boolean) => labels.filter((l) => locks[`${group}.${l.key}`] === value).map((l) => l.label);
  const [on, off] = [kept(true), kept(false)];
  if (on.length === 0 && off.length === 0) return null;
  const parts = [on.length ? `${joined(on)} on` : null, off.length ? `${joined(off)} off` : null].filter((x): x is string => x !== null);
  return `${what}: it keeps ${parts.join(", and ")}.`;
}

/** What the page says about a policy file, in one place: its state and the words for each. */
function useManaged() {
  const p = usePolicy().data;
  const settings = useExport().data?.settings;
  if (!p || (p.admin && !p.in_force && p.error === null)) return null;
  const sending = settings !== undefined && (settings.journald || settings.file !== null);
  const contact = [p.contact.name, p.contact.email, p.contact.url].filter((x): x is string => x !== null);
  return {
    p,
    settings,
    sending,
    contact,
    /** A file bigmand was pointed at with --policy-path, not the administrator's. */
    test: !p.admin,
    title: p.error !== null ? "Your organization's settings file is not used" : !p.admin ? "A test policy file is in use" : "Managed by your organization",
    org: p.contact.name ?? "Your organization",
  };
}

const ask = (contact: string[]) =>
  contact.length > 0 ? (
    <>
      Who to ask about these settings: <span className="[overflow-wrap:anywhere]">{contact.join(" · ")}</span>.
    </>
  ) : (
    "The file names no one to ask; ask whoever looks after this computer."
  );

/**
 * Said above every Setup view whenever an organization's policy file is
 * there: that Bigman is managed, how much is decided for you, whether records
 * leave, and who to ask. The full account is one view away and never folded.
 */
function ManagedSummary({ onDetails }: { onDetails: (() => void) | undefined }) {
  const m = useManaged();
  if (!m) return null;
  const { p, settings, sending } = m;
  const fixed = Object.keys(p.locks).length;
  return (
    <section aria-labelledby="managed" className="flex flex-col gap-1 border-b border-rule px-6 py-4">
      <h2 id="managed" className="m-0 text-body font-semibold text-ink">
        {m.title}
      </h2>
      <p className="m-0 max-w-[56ch] text-ink">
        {p.error !== null ? (
          <>
            <span className="break-all font-mono text-small">{p.path}</span> is there, but Bigman does not use it, because {NOT_USED[p.error]}. Until
            it is fixed, nothing is set by your organization and every setting is yours to choose.
          </>
        ) : m.test ? (
          "bigmand was started with --policy-path, so it reads a test file instead of /etc/bigman/policy.toml and applies it as described here."
        ) : (
          `${m.org} manages Bigman on this computer. It decides ${plural(fixed, "setting")}, each shown in Settings with a lock, and ${
            settings === undefined ? "may receive records from it" : sending ? `receives ${SENT[settings.min_severity]}, what you decide about them, changes to settings, and a status record ${every(settings.heartbeat_secs)}` : "receives nothing from it"
          }. Everything else is yours to decide.`
        )}
      </p>
      <p className="m-0 max-w-[56ch] text-ink-muted">
        {ask(m.contact)} Bigman still runs as you, and you can stop it{sending ? "; your organization then sees that it stopped" : ""}.
      </p>
      {/* On that view already, the account is just below. */}
      {onDetails && (
        <div className="-ml-3">
          <ActionButton variant="quiet" onClick={onDetails}>
            {p.error !== null ? "Why it is not used" : "What it sets, and exactly what it receives"}
          </ActionButton>
        </div>
      )}
    </section>
  );
}

/** The full account of a policy: what it fixes, what is sent, what it could not apply, and where it comes from. */
function ManagedDetails() {
  const m = useManaged();
  if (!m) return null;
  const { p, settings, sending } = m;
  const fixedExport = Object.keys(EXPORT_LOCKS).filter((k) => k in p.locks);
  const checks = keptSentence(p.locks, "checks", SWITCHES, "Checks that run on their own");
  const notes = keptSentence(p.locks, "notifications", CATEGORIES, "Notifications");
  const skipped = [...p.unknown.map((k) => ({ key: k, why: "this version of Bigman does not know this setting" })), ...p.invalid.map((i) => ({ key: i.key, why: i.message }))];
  const muted = "m-0 max-w-[56ch] text-ink-muted";
  return (
    <Setting title={p.error !== null ? "Why your organization's settings file is not used" : m.test ? "The test policy file" : "What your organization sets and receives"}>
      {m.test && (
        <p className="m-0 max-w-[56ch] text-ink">
          bigmand reads a test policy file, <span className="break-all font-mono text-small">{p.path}</span>, instead of /etc/bigman/policy.toml,
          because it was started with --policy-path. It applies that file as described here, but its records say a test file is in use and do not
          report this computer as managed.
        </p>
      )}
      {p.error !== null ? (
        <>
          <p className="m-0 max-w-[56ch] text-ink">
            <span className="break-all font-mono text-small">{p.path}</span> is there, but Bigman does not use it, because {NOT_USED[p.error]}. Until
            it is fixed, nothing is set by your organization and every setting is yours to choose. If records are sent, every heartbeat tells your
            organization this.
          </p>
          {p.detail && <p className="m-0 max-w-[56ch] whitespace-pre-wrap font-mono text-small text-ink-muted [overflow-wrap:anywhere]">{p.detail}</p>}
        </>
      ) : (
        <>
          <p className={muted}>{checks ?? "It does not fix which checks run on their own."}</p>
          {notes && <p className={muted}>{notes}</p>}
          {settings &&
            (sending ? (
              <>
                <p className="m-0 max-w-[56ch] font-semibold text-ink">What is sent</p>
                <WhatIsSent settings={settings} />
              </>
            ) : (
              <p className={muted}>What is sent: nothing. Sending records is off, so your organization receives nothing from Bigman on this computer.</p>
            ))}
          {fixedExport.length > 0 && <p className={muted}>Your organization decides {joined(fixedExport.map((k) => EXPORT_LOCKS[k] ?? k))}.</p>}
          {skipped.length > 0 && (
            <div className="flex max-w-[56ch] flex-col gap-1">
              <p className={muted}>
                {plural(skipped.length, "line")} of the file {skipped.length === 1 ? "is" : "are"} not used, so {skipped.length === 1 ? "that setting stays" : "those settings stay"} yours:
              </p>
              <ul className="m-0 flex list-none flex-col gap-1 p-0 text-small">
                {skipped.map((k) => (
                  <li key={k.key}>
                    <span className="font-mono text-ink">{k.key}</span>
                    <span className="text-ink-muted"> · {k.why}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}
      <p className={muted}>
        Bigman reads only what your account can read. You can stop it in Readiness
        {sending ? "; your organization then sees a last record saying it stopped, or heartbeats that stop arriving." : "."}
        {!m.test && p.error === null && ` The settings come from ${p.path}, which only an administrator of this computer can change.`}
      </p>
    </Setting>
  );
}

/** Stops bigmand and quits, since the open app would start it again. */
function StopChecks({ services, update }: { services: boolean; update: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <div>
        <ActionButton variant="quiet" onClick={() => setOpen(true)}>
          Stop background checks…
        </ActionButton>
      </div>
      <PreviewDialog
        open={open}
        onOpenChange={setOpen}
        title="Stop background checks"
        confirmLabel="Stop and quit Bigman"
        plan={
          <div className="flex max-w-[56ch] flex-col gap-3 text-ink">
            <p className="m-0">
              bigmand stops and Bigman quits. Until you open Bigman again{services ? " or log in" : ""}, new downloads
              and project folders are not checked, Activity and Network record nothing, decoy files are not watched, and
              the daily security-update check does not run.
            </p>
            {update && (
              <p className="m-0">
                Still on, because the background services are installed: their daily signature timer, which downloads
                only on a day bigmand did not. Remove the services to stop it too.
              </p>
            )}
            <p className="m-0 text-ink-muted">Reports, Activity history and canary files stay as they are.</p>
          </div>
        }
        onConfirm={async () => {
          await desktopShell().stopAndQuit();
          return "Background checks stopped.";
        }}
      />
    </>
  );
}

/**
 * Bigman's own readiness. What is left comes first, each item with the one
 * thing to do about it; what already works folds to a line each, and the
 * optional items follow. None of it is a finding about the computer.
 */
function Readiness({ down }: { down: boolean }) {
  const health = useHealth();
  const readiness = useReadiness();
  const client = useQueryClient();
  const openProtect = useShell((s) => s.openProtect);
  const r = readiness.data;
  const items = r ? readinessItems(r) : [];
  // Whether background checks run is known before the rest can be read.
  const background = { id: "background" as const, done: health.data ? true : down ? false : null };
  const required = items.filter((i) => i.required && i.id !== "background");
  const optional = items.filter((i) => !i.required);
  const left = required.filter((i) => !i.done);
  const ready = required.filter((i) => i.done);
  const go = { openProtect: (view: "startup" | "canaries") => openProtect(view) };
  const count = left.length + (background.done === false ? 1 : 0);
  // Named by what is true now: an item left to set up says what is missing, as the others do.
  const backgroundTitle =
    background.done === true
      ? "Background checks are running"
      : background.done === false
        ? "Background checks are not running"
        : "Checking whether background checks are running";
  const backgroundItem = (folded: boolean) => (
    <Item key="background" title={backgroundTitle} done={background.done} folded={folded}>
      <p className="m-0 max-w-[56ch] text-ink-muted">
        {health.data
          ? `bigmand ${health.data.version} runs as you and keeps its data in ${health.data.state_dir}. It keeps running after you close this window, until you log out${r?.services ? "; it also starts when you log in" : ""}.`
          : down
            ? "bigmand is not running, so nothing else can be checked or changed yet."
            : "Checking…"}
      </p>
      {health.data && (
        <>
          <StopChecks services={r?.services ?? false} update={(r?.login.update ?? "off") !== "off"} />
          <p className="m-0 max-w-[56ch] text-small text-ink-muted">
            The tray menu&apos;s Quit and stop background checks does the same, and so does <span className="font-mono">bigman daemon stop</span> in a
            terminal.
          </p>
        </>
      )}
      {down && (
        <div>
          <ActionButton variant="primary" onClick={() => void client.invalidateQueries()}>
            Start background checks
          </ActionButton>
        </div>
      )}
    </Item>
  );
  return (
    <div className="flex flex-col gap-5">
      <p className="m-0 max-w-[56ch] text-ink">
        <span className="font-semibold">
          {down
            ? "Background checks are not running, so nothing else can be checked yet."
            : !r
              ? readiness.isError
                ? "Readiness could not be read."
                : "Checking…"
              : count === 0
                ? "Ready: everything Bigman needs for its checks is in place."
                : `${count === 1 ? "One thing" : `${String(count)} things`} left to set up; ${String(ready.length + (background.done ? 1 : 0))} in place.`}
        </span>{" "}
        <span className="text-ink-muted">This is about Bigman itself, not a finding about your computer.</span>
      </p>
      {readiness.isError && !down && <IncompleteNotice title="Readiness could not be read" errors={[readiness.error.message]} />}

      {(count > 0 || background.done === null) && (
        <section aria-labelledby="left" className="flex flex-col">
          <h2 id="left" className="m-0 text-body font-semibold text-ink-muted">
            Left to set up
          </h2>
          <ul className="m-0 list-none p-0">
            {background.done !== true && backgroundItem(false)}
            {r &&
              left.map((item) => (
                <Item key={item.id} title={item.pending} done={false}>
                  <ReadyDetail item={item} readiness={r} go={go} />
                  {item.id === "sources" && <AllSources sources={r.sources} />}
                </Item>
              ))}
          </ul>
        </section>
      )}

      {(background.done === true || ready.length > 0) && (
        <section aria-labelledby="in-place" className="flex flex-col">
          <h2 id="in-place" className="m-0 text-body font-semibold text-ink-muted">
            In place
          </h2>
          <ul className="m-0 list-none p-0">
            {background.done === true && backgroundItem(true)}
            {r &&
              ready.map((item) => (
                <Item key={item.id} title={item.title} done folded>
                  <ReadyDetail item={item} readiness={r} go={go} />
                  {item.id === "sources" && <AllSources sources={r.sources} />}
                </Item>
              ))}
          </ul>
        </section>
      )}

      {r && (
        <section aria-labelledby="optional" className="flex flex-col">
          <h2 id="optional" className="m-0 text-body font-semibold text-ink-muted">
            Optional
          </h2>
          <ul className="m-0 list-none p-0">
            {optional.map((item) => (
              <Item key={item.id} title={item.title} done={item.done ? true : null} folded={item.done}>
                <ReadyDetail item={item} readiness={r} go={go} />
              </Item>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** Every source and what it last did, folded: the gaps are listed above it. */
function AllSources({ sources }: { sources: readonly SourceStatus[] }) {
  const now = nowSeconds();
  return (
    <div className="max-w-[56ch] text-small">
      <Disclosure panel={false} summary={<span className="text-ink-muted">What is collected ({String(sources.length)} sources)</span>}>
        <p className="m-0 mb-2 text-ink-muted">
          Each source reads as you, without administrator access. Only the security-update check, the signature download and the lists fetched after an install use the network,
          for public data.
        </p>
        <ul className="m-0 flex list-none flex-col gap-1 p-0">
          {sources.map((source) => (
            <li key={source.name}>
              <span className="text-ink">{source.label}</span>
              <span className="text-ink-muted">
                {" · "}
                {source.off
                  ? "off"
                  : source.ok
                    ? source.last_run === null
                      ? "starting"
                      : source.name.startsWith("export_")
                        ? `last record ${ago(source.last_run, now)}`
                        : `ran ${ago(source.last_run, now)}`
                    : source.name.startsWith("export_")
                      ? "not sending; records wait and are retried"
                      : `not collected (${SKIP_REASON[source.why ?? "failed"].toLowerCase()})`}
              </span>
            </li>
          ))}
        </ul>
      </Disclosure>
    </div>
  );
}

/** A setting: a heading, a sentence and its controls, without a done state. */
function Setting({ title, children }: { title: string; children: ReactNode }) {
  return (
    <li className="flex flex-col gap-2 border-b border-rule py-4 first:pt-0 last:border-b-0">
      <h2 className="m-0 text-body font-semibold text-ink">{title}</h2>
      {children}
    </li>
  );
}

const VIEWS: readonly { id: SetupView; label: string }[] = [
  { id: "readiness", label: "Readiness" },
  { id: "settings", label: "Settings" },
  { id: "leaves", label: "What leaves this computer" },
];

/**
 * Three views instead of one long page: what Bigman needs to do its checks,
 * how it behaves, and what goes to anyone else. On a managed computer the
 * statement of who manages it stays above all three.
 */
export function SetupPage() {
  const health = useHealth();
  const { setupView, setSetupView } = useShell();
  const managed = useManaged();
  const [extension, setExtension] = useState("");
  const [theme, setTheme] = useState<ThemeChoice>(storedTheme);
  const validExtension = extension === "" || /^[a-p]{32}$/.test(extension);
  const down = health.error instanceof DisconnectedError;

  return (
    <>
      <PageHeader title="Setup" />
      <ManagedSummary onDetails={setupView === "leaves" ? undefined : () => setSetupView("leaves")} />
      <SegmentedTabs label="Setup" tabs={VIEWS} active={setupView} onSelect={setSetupView} />
      <div role="tabpanel" aria-label={VIEWS.find((v) => v.id === setupView)?.label} className="px-6 py-5">
        {setupView === "readiness" && <Readiness down={down} />}

        {setupView === "settings" && (
          <ul className="m-0 list-none p-0">
            <Setting title="Checks that run on their own">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                While background checks run, these happen without you asking. The running system, AI skills, hardening suggestions, startup files
                and package sources are also checked on a schedule; they only read this computer. Findings appear in Activity, and as a desktop
                notification if you allow it under Notifications.
              </p>
              <AutomaticChecks disabled={down} />
            </Setting>

            <Setting title="Notifications">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Entries gather for 30 seconds into one desktop notification, at most one a minute. Activity always has everything; these only
                choose what interrupts you.
              </p>
              <div className="max-w-[40rem]">
                <Notifications disabled={down} />
              </div>
            </Setting>

            <Setting title="Usage log">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Keeps a file on this computer of what gets used: views you open, buttons you press, <span className="font-mono text-small">bigman</span>{" "}
                commands you or an AI agent run, and which findings notified you. Never file names, addresses or what a finding was about. Read it with{" "}
                <span className="font-mono text-small">bigman usage</span>, or hand it to someone who can suggest improvements.
              </p>
              <div className="max-w-[40rem]">
                <UsageLogSwitch disabled={down} />
              </div>
            </Setting>

            <Setting title="Browser extension">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Lets the browser extension send downloads and installer links to Bigman. Firefox needs nothing more. For Chrome or Chromium, load
                the extension unpacked, then paste its ID from the Extensions page.
              </p>
              <div className="flex max-w-md flex-col gap-2">
                <TextField label="Chrome extension ID (optional)" value={extension} onChange={(v) => setExtension(v.trim())} mono hint="32 letters from a to p. Leave empty for Firefox only." />
                <div>
                  <ActionDialog action={{ kind: "register_native_host", extension_id: extension || null }} label="Connect…" disabled={down || !validExtension} />
                </div>
              </div>
            </Setting>

            <Setting title="Appearance">
              <Select
                label="Theme"
                value={theme}
                options={THEMES}
                onChange={(value) => {
                  setTheme(value);
                  applyTheme(value);
                }}
              />
            </Setting>
          </ul>
        )}

        {setupView === "leaves" && (
          <ul className="m-0 list-none p-0">
            <ManagedDetails />
            <Setting title="Sending records to a log collector">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                For organizations whose log collector, such as a Wazuh agent, gathers security events. Bigman writes each record on this computer,
                to the system journal or a file, and the collector forwards it. You see a real record before anything starts. To leave out evidence
                or lower-rated entries, use <span className="font-mono text-small">bigman export set</span> in a terminal.
              </p>
              <Export disabled={down} listedAbove={managed !== null && managed.sending && managed.p.error === null} />
            </Setting>

            <Setting title="What Bigman downloads">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Public data only, once a day: your distribution&apos;s security data and the list of exploited vulnerabilities for the update check,
                and ClamAV&apos;s malware signatures. No list of your packages or files is sent to get them. Settings turns either off. A check you
                start uses the network only when it says so, such as fetching an installer from an HTTPS address.
              </p>
            </Setting>

            <Setting title="Your data">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Reports stay on this computer in a private folder (mode 0700) and leave it only when you export one. A report can contain local
                paths, file hashes and the source of scripts you inspected. Bigman sends no telemetry.
              </p>
            </Setting>
          </ul>
        )}
      </div>
    </>
  );
}
