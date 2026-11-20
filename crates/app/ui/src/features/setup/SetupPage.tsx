import { Circle, CircleCheck, Dot } from "lucide-react";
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
import { useShell } from "@/shell/store";

/**
 * One line of the checklist. `done` is true or false for steps that can be
 * completed; null for settings and information, which get a neutral marker.
 */
function Item({ title, done, children }: { title: string; done: boolean | null; children: ReactNode }) {
  const Mark = done === null ? Dot : done ? CircleCheck : Circle;
  return (
    <li className="grid grid-cols-[1.25rem_minmax(0,1fr)] gap-x-3 border-b border-rule py-4 last:border-b-0">
      <Mark aria-hidden size={18} className={`mt-0.5 ${done ? "text-ink" : "text-ink-muted"}`} />
      <div className="flex min-w-0 flex-col gap-2">
        <h2 className="m-0 text-body font-semibold text-ink">
          {title}
          {done !== null && <span className="sr-only">{done ? " (done)" : " (not done)"}</span>}
        </h2>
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
  { key: "findings", label: "Findings to review", description: "Anything rated Review or High, from any source." },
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

/** Whether anything goes to a log collector, where, and the previewed way to change it. */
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

function Export({ disabled }: { disabled: boolean }) {
  const state = useExport();
  const locked = useLocked();
  const now = nowSeconds();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (state.isPending || locked === null) return <Skeleton shape="rows" count={2} />;
  if (state.isError) return <IncompleteNotice title="Sending settings could not be loaded" errors={[state.error.message]} />;
  const { settings, sinks, default_file } = state.data;
  const on = sinks.length > 0;
  const places = [settings.journald ? "the system journal" : null, settings.file].filter((p): p is string => p !== null).join(" and ");
  const fixed = Object.keys(EXPORT_LOCKS).filter((k) => locked.has(k));
  const offer = (next: ExportSettings) => ({ action: { kind: "export" as const, settings: next }, disabled: lockedChange(locked, settings, next) });
  const journal = offer({ ...settings, journald: true });
  const file = offer({ ...settings, file: default_file });
  const off = offer({ ...settings, journald: false, file: null });
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 max-w-[56ch] text-ink">
        {on
          ? `On: ${SENT[settings.min_severity]}${settings.evidence === "none" ? " without its evidence" : ""}, and a heartbeat ${every(settings.heartbeat_secs)}, go to ${places}.`
          : "Off: Bigman sends nothing off this computer."}
      </p>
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
        <p className="m-0 max-w-[56ch] text-small text-ink">
          {LOCKED_NOTE}: {joined(fixed.map((k) => EXPORT_LOCKS[k] ?? k))}.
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

/**
 * Said first in Setup whenever an organization's policy file is there: that
 * Bigman is managed, what is fixed, exactly what is sent and where, who to ask,
 * and that Bigman still runs as you. Nothing about being managed is left out.
 */
function Managed() {
  const policy = usePolicy();
  const state = useExport();
  const p = policy.data;
  if (!p || (p.admin && !p.in_force && p.error === null)) return null;
  const tried = !p.admin;
  const title = p.error !== null ? "Your organization's settings file is not used" : tried ? "A test policy file is in use" : "Managed by your organization";
  const settings = state.data?.settings;
  const sending = settings !== undefined && (settings.journald || settings.file !== null);
  const places = settings ? [settings.journald ? "the system journal" : null, settings.file].filter((x): x is string => x !== null).join(" and ") : "";
  const fixedExport = Object.keys(EXPORT_LOCKS).filter((k) => k in p.locks);
  const contact = [p.contact.name, p.contact.email, p.contact.url].filter((x): x is string => x !== null);
  const checks = keptSentence(p.locks, "checks", SWITCHES, "Checks that run on their own");
  const notes = keptSentence(p.locks, "notifications", CATEGORIES, "Notifications");
  const fixed = Object.keys(p.locks).length;
  const org = p.contact.name ?? "Your organization";
  // The one plain statement: who manages it, how much it decides, and what it receives.
  const statement =
    p.error !== null || tried
      ? null
      : `${org} manages Bigman on this computer. It decides ${plural(fixed, "setting")}, shown below as set by your organization, and ${
          settings === undefined ? "may receive records from it" : sending ? `receives ${SENT[settings.min_severity]} and a heartbeat ${every(settings.heartbeat_secs)}` : "receives nothing from it"
        }. Everything else is yours to decide.`;
  const ask =
    contact.length > 0 ? (
      <>
        Who to ask about these settings: <span className="break-all">{contact.join(" · ")}</span>.
      </>
    ) : (
      "The file names no one to ask; ask whoever looks after this computer."
    );
  // The statement and who to ask are always in view; the details are one click away.
  if (statement) {
    return (
      <li className="flex flex-col gap-2 border-b border-rule py-4">
        <h2 className="m-0 text-title font-semibold text-ink">{title}</h2>
        <p className="m-0 max-w-[56ch] font-semibold text-ink">{statement}</p>
        <p className="m-0 max-w-[56ch] text-ink-muted">
          {ask} Bigman still runs as you, and you can stop it{sending ? "; your organization then sees that it stopped" : ""}.
        </p>
        <div className="max-w-[56ch]">
          <Disclosure panel={false} summary={<span className="text-ink">What your organization sets, and exactly what it receives</span>}>
            <div className="flex flex-col gap-2">
              <p className="m-0 text-ink-muted">{checks ?? "It does not fix which checks run on their own."}</p>
              {notes && <p className="m-0 text-ink-muted">{notes}</p>}
              {settings && (
                <p className="m-0 text-ink-muted">
                  {sending
                    ? `What is sent: ${SENT[settings.min_severity]}${settings.evidence === "none" ? ", without its evidence," : ", with its evidence (the lines of scripts and files Bigman flagged, up to 8 KiB each),"} and a heartbeat ${every(settings.heartbeat_secs)} are written to ${places} on this computer, where your organization's log collector can pick them up. Records can contain file paths, program names, network addresses and package names. The heartbeat says that Bigman is running, which checks are on and which settings file is in force. Whole files and Bigman's reports are not sent.`
                    : "What is sent: nothing. Sending records is off, so your organization receives nothing from Bigman on this computer."}
                  {fixedExport.length > 0 ? ` Your organization fixes ${joined(fixedExport.map((k) => EXPORT_LOCKS[k] ?? k))}.` : ""}
                </p>
              )}
              {(p.unknown.length > 0 || p.invalid.length > 0) && (
                <p className="m-0 text-ink-muted">
                  Some lines of the file are not used, so those settings stay yours:{" "}
                  {[...p.unknown.map((k) => `${k} (not something this version of Bigman knows)`), ...p.invalid.map((i) => `${i.key} (${i.message})`)].join("; ")}.
                </p>
              )}
              <p className="m-0 text-ink-muted">
                Bigman reads only what your account can read. You can stop it under Bigman&apos;s readiness
                {sending ? "; your organization then sees a last record saying it stopped, or heartbeats that stop arriving." : "."} The settings
                come from {p.path}, which only an administrator of this computer can change.
              </p>
            </div>
          </Disclosure>
        </div>
      </li>
    );
  }
  return (
    <Item title={title} done={null}>
      {tried && (
        <p className="m-0 max-w-[56ch] text-ink">
          bigmand reads a test policy file, <span className="break-all font-mono">{p.path}</span>, instead of /etc/bigman/policy.toml,
          because it was started with --policy-path. It applies that file as described here, but its records say a test file is in
          use and do not report this computer as managed.
        </p>
      )}
      {p.error !== null ? (
        <>
          <p className="m-0 max-w-[56ch] text-ink">
            <span className="break-all font-mono">{p.path}</span> is there, but Bigman does not use it, because {NOT_USED[p.error]}.
            Until it is fixed, nothing is set by your organization and every setting below is yours to choose. If records are sent,
            every heartbeat tells your organization this.
          </p>
          {p.detail && <p className="m-0 max-w-[56ch] whitespace-pre-wrap break-all font-mono text-small text-ink-muted">{p.detail}</p>}
        </>
      ) : (
        <>
          <p className="m-0 max-w-[56ch] text-ink-muted">{checks ?? "It does not fix which checks run on their own."}</p>
          {notes && <p className="m-0 max-w-[56ch] text-ink-muted">{notes}</p>}
          {settings && (
            <p className="m-0 max-w-[56ch] text-ink-muted">
              {sending
                ? `What is sent: ${SENT[settings.min_severity]}${settings.evidence === "none" ? ", without its evidence," : ", with its evidence (the lines of scripts and files Bigman flagged, up to 8 KiB each),"} and a heartbeat ${every(settings.heartbeat_secs)} are written to ${places} on this computer, where your organization's log collector can pick them up. Records can contain file paths, program names, network addresses and package names. The heartbeat says that Bigman is running, which checks are on and which settings file is in force. Whole files and Bigman's reports are not sent.`
                : "What is sent: nothing. Sending records is off, so your organization receives nothing from Bigman on this computer."}
              {fixedExport.length > 0 ? ` Your organization fixes ${joined(fixedExport.map((k) => EXPORT_LOCKS[k] ?? k))}.` : ""}
            </p>
          )}
          {(p.unknown.length > 0 || p.invalid.length > 0) && (
            <p className="m-0 max-w-[56ch] text-ink-muted">
              Some lines of the file are not used, so those settings stay yours:{" "}
              {[...p.unknown.map((k) => `${k} (not something this version of Bigman knows)`), ...p.invalid.map((i) => `${i.key} (${i.message})`)].join("; ")}.
            </p>
          )}
        </>
      )}
      <p className="m-0 max-w-[56ch] text-ink-muted">
        Bigman still runs as you. It reads only what your account can read, and you can stop it under Bigman&apos;s readiness
        {sending ? "; your organization then sees a last record saying it stopped, or heartbeats that stop arriving." : "."}
      </p>
      <p className="m-0 max-w-[56ch] text-ink-muted">
        {contact.length > 0 ? (
          <>
            Who to ask about these settings: <span className="break-all">{contact.join(" · ")}</span>.
          </>
        ) : (
          "The file names no one to ask; ask whoever looks after this computer."
        )}
        {!tried && ` The settings come from ${p.path}, which only an administrator of this computer can change.`}
      </p>
    </Item>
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

/** Bigman's own readiness: every item has a done state, so the list can read complete. */
function Readiness({ down }: { down: boolean }) {
  const health = useHealth();
  const readiness = useReadiness();
  const client = useQueryClient();
  const openProtect = useShell((s) => s.openProtect);
  const r = readiness.data;
  const items = r ? readinessItems(r) : [];
  const required = items.filter((i) => i.required);
  const optional = items.filter((i) => !i.required);
  const left = required.filter((i) => !i.done).length;
  const go = { openProtect: (view: "startup" | "canaries") => openProtect(view) };
  return (
    <section aria-labelledby="readiness" className="flex flex-col gap-1 py-4">
      <h2 id="readiness" tabIndex={-1} className="m-0 rounded-control text-title font-semibold text-ink outline-none">
        Bigman&apos;s readiness
      </h2>
      <p className="m-0 max-w-[56ch] text-ink-muted">
        {down
          ? "Background checks are not running, so nothing else can be checked yet."
          : !r
            ? readiness.isError
              ? "Readiness could not be read."
              : "Checking…"
            : left === 0
              ? "Ready: every tool, source and check Bigman needs is working. This is about Bigman itself, not a finding about your computer."
              : `${String(required.length - left)} of ${String(required.length)} ready. This is about Bigman itself, not a finding about your computer.`}
      </p>
      {readiness.isError && !down && <IncompleteNotice title="Readiness could not be read" errors={[readiness.error.message]} />}
      <ul className="m-0 list-none p-0">
        <Item title="Background checks are running" done={health.data ? true : down ? false : null}>
          <p className="m-0 max-w-[56ch] text-ink-muted">
            {health.data
              ? `bigmand ${health.data.version} runs as you and keeps its data in ${health.data.state_dir}. It keeps running after you close this window, until you log out${r?.services ? "; it also starts when you log in" : ""}.`
              : down
                ? "bigmand is not running, so nothing below can be checked or changed yet."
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
        {r &&
          required
            .filter((i) => i.id !== "background")
            .map((item) => (
              <Item key={item.id} title={item.title} done={item.done}>
                <ReadyDetail item={item} readiness={r} go={go} />
                {item.id === "sources" && <AllSources sources={r.sources} />}
              </Item>
            ))}
      </ul>
      {r && (
        <>
          <h3 className="m-0 mt-4 text-body font-semibold text-ink-muted">Optional</h3>
          <ul className="m-0 list-none p-0">
            {optional.map((item) => (
              <Item key={item.id} title={item.title} done={item.done ? true : null}>
                <ReadyDetail item={item} readiness={r} go={go} />
              </Item>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** Every source and what it last did, folded: the gaps are listed above it. */
function AllSources({ sources }: { sources: readonly SourceStatus[] }) {
  const now = nowSeconds();
  return (
    <div className="max-w-[56ch] text-small">
      <Disclosure panel={false} summary={<span className="text-ink-muted">What is collected ({String(sources.length)} sources)</span>}>
        <p className="m-0 mb-2 text-ink-muted">
          Each source reads as you, without administrator access. Only the security-update check and the signature download use the network,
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
    <li className="flex flex-col gap-2 border-b border-rule py-4 last:border-b-0">
      <h3 className="m-0 text-body font-semibold text-ink">{title}</h3>
      {children}
    </li>
  );
}

export function SetupPage() {
  const health = useHealth();
  const [extension, setExtension] = useState("");
  const [theme, setTheme] = useState<ThemeChoice>(storedTheme);
  const validExtension = extension === "" || /^[a-p]{32}$/.test(extension);
  const down = health.error instanceof DisconnectedError;

  return (
    <>
      <PageHeader title="Setup" />
      <div className="flex flex-col px-6 py-2">
        <ul className="m-0 list-none p-0">
          <Managed />
        </ul>
        <Readiness down={down} />

        <section aria-labelledby="settings" className="flex flex-col gap-1 border-t border-rule py-4">
          <h2 id="settings" className="m-0 text-title font-semibold text-ink">
            Settings
          </h2>
          <ul className="m-0 list-none p-0">
            <Setting title="Checks that run on their own">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                While background checks run, these happen without you asking. The running system, AI skills, hardening suggestions,
                startup files and package sources are also checked on a schedule; they only read this computer. Findings appear in
                Activity, and as a desktop notification if you allow it under Notifications.
              </p>
              <AutomaticChecks disabled={down} />
            </Setting>

            <Setting title="Notifications">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Entries gather for 30 seconds into one desktop notification, at most one a minute. Activity always has everything;
                these only choose what interrupts you.
              </p>
              <Notifications disabled={down} />
            </Setting>

            <Setting title="Sending records to a log collector">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                For organizations whose log collector, such as a Wazuh agent, gathers security events. Bigman writes each record on this
                computer, to the system journal or a file, and the collector forwards it. You see a real record before anything starts. To
                leave out evidence or lower-severity entries, use <span className="font-mono">bigman export set</span>.
              </p>
              <Export disabled={down} />
            </Setting>

            <Setting title="Browser extension">
              <p className="m-0 max-w-[56ch] text-ink-muted">
                Lets the browser extension send downloads and installer links to Bigman. Firefox needs nothing more. For Chrome or
                Chromium, load the extension unpacked, then paste its ID from the Extensions page.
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
        </section>

        <section aria-labelledby="your-data" className="flex flex-col gap-2 border-t border-rule py-4">
          <h2 id="your-data" className="m-0 text-title font-semibold text-ink">
            Your data
          </h2>
          <p className="m-0 max-w-[56ch] text-ink-muted">
            Reports stay on this computer in a private folder (mode 0700) and leave it only when you export one. A report can contain local
            paths, file hashes and the source of scripts you inspected. Bigman sends no telemetry. If sending records to a log collector is
            on, each Activity entry is also written to the system journal or a file for that collector. Bigman downloads public data for the
            daily security-update check and ClamAV signatures once a day; turn either off under Checks that run on their own. Checks you
            start use the network only when they say so, such as fetching an installer from an HTTPS address.
          </p>
        </section>
      </div>
    </>
  );
}
