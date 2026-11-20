// The export settings for browser dev mode and tests: the same wording core's
// export::plan uses, and one sink failing in the "incomplete" scenario.
import type { ActionOutcome, ActionPlan, ExportSettings, ExportStatus, SourceStatus } from "@/ipc";
import { NOW } from "./fixtures";

export const DEFAULT_FILE = "/home/sam/.local/state/bigman/export/events.jsonl";
const JOURNAL = "/run/systemd/journal/socket";
const FAILURE = "Cannot write to the journal at /run/systemd/journal/socket: No such file or directory (os error 2)";

export const EXPORT_OFF: ExportSettings = { journald: false, file: null, min_severity: "info", evidence: "full", heartbeat_secs: 300 };

/** In the "incomplete" scenario the journal sink is on and cannot write. */
export function seedExport(scenario: string): ExportSettings {
  return scenario === "incomplete" ? { ...EXPORT_OFF, journald: true } : EXPORT_OFF;
}

function sinks(s: ExportSettings, failing: boolean) {
  const out: { name: string; target: string; ok: boolean }[] = [];
  if (s.journald) out.push({ name: "journald", target: JOURNAL, ok: !failing });
  if (s.file !== null) out.push({ name: "file", target: s.file, ok: true });
  return out;
}

const LABEL: Record<string, string> = { journald: "Sending records to the system journal", file: "Sending records to a file" };

export function exportStatus(s: ExportSettings, failing: boolean): ExportStatus {
  return {
    settings: s,
    default_file: DEFAULT_FILE,
    sinks: sinks(s, failing).map((k) => ({
      name: k.name,
      label: LABEL[k.name] ?? k.name,
      target: k.target,
      ok: k.ok,
      last_error: k.ok ? null : FAILURE,
      last_sent: k.ok ? NOW - 40 : null,
      retry_at: k.ok ? null : NOW + 120,
      cursor: 4810,
      pending: k.ok ? 0 : 12,
    })),
  };
}

/** The sinks as source statuses, as bigmand lists them beside its sources. */
export function exportSources(s: ExportSettings, failing: boolean): SourceStatus[] {
  return sinks(s, failing).map((k) => ({
    name: `export_${k.name}`,
    label: LABEL[k.name] ?? k.name,
    last_run: k.ok ? NOW - 40 : null,
    ok: k.ok,
    off: false,
    why: k.ok ? null : "failed",
    detail: k.ok ? "" : FAILURE,
  }));
}

function destinations(s: ExportSettings): string {
  return [s.journald ? "the system journal" : null, s.file].filter((x): x is string => x !== null).join(" and ");
}

const enabled = (s: ExportSettings) => s.journald || s.file !== null;

const SAMPLE = {
  bigman: {
    schema: "bigman.event/1",
    kind: "event",
    id: "94499280517b513105d49e38497f0a6d:1000:9f3c2a7d51e04b86:4812",
    event_id: 4812,
    at: "2026-11-19T14:02:11Z",
    host: "sam-laptop",
    host_id: "94499280517b513105d49e38497f0a6d",
    user: "sam",
    uid: 1000,
    version: "0.2.0",
    store_id: "9f3c2a7d51e04b86",
    source: "download",
    rule: "desktop.masquerade",
    severity: "high",
    level: 3,
    summary: "New in Downloads: Invoice.pdf.desktop · 1 finding to review",
    evidence: "/home/sam/Downloads/Invoice.pdf.desktop\nChecked with: Launcher check",
    evidence_truncated: false,
    key: "download:199c0029f85c16b532b9f9548a05d8e69a2443012e033f1de51af727d8213dec",
    first_seen: true,
    seen_before: 0,
    first_at: "2026-11-19T14:02:11Z",
  },
};

export function exportPlan(current: ExportSettings, next: ExportSettings): ActionPlan {
  const undo = "Undo puts the previous settings back.";
  if (!enabled(next)) {
    return {
      title: "Stop sending Bigman's records",
      verb: "Stop sending",
      summary: `Bigman stops writing records to ${destinations(current)}. One last record saying so is written first. Records already written stay where they are.`,
      details: "",
      undo,
      careful: false,
      facts: [],
      note: null,
      details_label: null,
    };
  }
  const starting = !enabled(current);
  const sample = next.evidence === "none" ? { bigman: { ...SAMPLE.bigman, evidence: undefined, evidence_truncated: undefined } } : SAMPLE;
  return {
    title: starting ? "Send Bigman's records to a log collector" : "Change what Bigman sends",
    verb: starting ? "Start sending" : "Save",
    summary: `Bigman writes every Activity entry, and a heartbeat every 5 minutes, to ${destinations(next)}. A log collector your organization runs, such as a Wazuh agent, can forward them from there; Bigman itself sends nothing over the network.\n\nRecords can contain file paths, file hashes, program names, network addresses and, in the evidence, lines of scripts Bigman flagged. Bigman runs as you, so you can turn this off or stop Bigman at any time; turning it off is itself written as a record.`,
    details: JSON.stringify(sample, null, 2),
    undo,
    careful: false,
    facts: [
      { label: "System journal", value: next.journald ? `On, through ${JOURNAL} as SYSLOG_IDENTIFIER=bigman` : "Off" },
      { label: "File", value: next.file !== null ? `${next.file}, mode 0600 in a 0700 folder; a new file every 10 MiB, 3 kept` : "Off" },
      { label: "Entries sent", value: "All: Info, Review and High" },
      { label: "Evidence", value: next.evidence === "full" ? "Included, up to 8 KiB per entry" : "Left out" },
      { label: "Heartbeat", value: "Every 5 minutes" },
      // As core's export preview words them (OTHER_RECORDS, ON_EVERY_RECORD, IN_EACH_HEARTBEAT).
      { label: "In each heartbeat", value: "That Bigman is running and for how long, which checks are on, whether each check and destination is working, these export settings, the newest entry's number, and which policy is in force." },
      { label: "Other records", value: "An entry that is sent being closed or reopened: by which account, with which choice, and the entry's sentence. A change to a setting or to your organization's policy: the setting, its old and new value (the export file's path among them) and whether you, the policy or Bigman made it. Bigman starting or stopping, with when and how it last stopped. A check or a destination that stops or starts working. A test record when you run bigman export test." },
      { label: "On every record", value: "This computer's hostname and an ID derived from its machine ID (never the machine ID itself), your account name and user ID, Bigman's version, and a random ID for Bigman's data on this computer." },
    ],
    note: starting ? "Sending starts with the next entry; earlier Activity is not sent." : null,
    details_label: "Your newest Activity entry as it would be sent (one line of JSON, shown indented)",
  };
}

export function exportDone(old: ExportSettings, next: ExportSettings): ActionOutcome {
  const message = !enabled(next)
    ? `Bigman no longer sends records. A last record saying so went to ${destinations(old)}.`
    : !enabled(old)
      ? `Sending to ${destinations(next)}. A heartbeat goes out now; bigman export status shows whether records arrive.`
      : `Saved. Sending to ${destinations(next)}.`;
  return { message, report: null, undo: { kind: "export", settings: old } };
}
