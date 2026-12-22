// The administrator's policy for browser dev mode and tests, as core's policy
// module applies it: `?scenario=managed` has a policy in force,
// `?scenario=managed-error` a file that is there but not used.
import type { PolicyStatus } from "@/ipc";

const PATH = "/etc/bigman/policy.toml";

const NONE: PolicyStatus = {
  path: PATH,
  admin: true,
  managed: false,
  in_force: false,
  sha256: null,
  error: null,
  detail: null,
  locks: {},
  contact: { name: null, email: null, url: null },
  unknown: [],
  invalid: [],
};

/** Core's policy::label, for the refusal sentence. */
const LABEL: Record<string, string> = {
  "checks.check_updates": "Check for security updates",
  "checks.watch_downloads": "Check new downloads",
  "checks.watch_projects": "Check new project folders",
  "checks.update_signatures": "Update malware signatures",
  "checks.check_installs": "Check packages after an install",
  "notifications.findings": "Notifications for findings to look at first",
  "notifications.minor_findings": "Notifications for findings that can wait",
  "notifications.new_connections": "Notifications for new connections",
  "notifications.new_listeners": "Notifications for new listening programs",
  "notifications.packages": "Notifications for package changes",
  "notifications.denials": "Notifications for denials",
  "export.journald": "Sending records to the system journal",
  "export.file": "Writing records to a file",
  "export.min_severity": "Which Activity entries are sent",
  "export.evidence": "Whether records include evidence",
  "export.heartbeat_secs": "How often a heartbeat is sent",
};

export function seedPolicy(scenario: string): PolicyStatus {
  if (scenario === "managed") {
    return {
      ...NONE,
      managed: true,
      in_force: true,
      sha256: "9dac7bb7ac0fd472cfe734ff19779627e345922d4339f36beab8053154809fd2",
      locks: {
        "checks.check_updates": true,
        "checks.watch_downloads": true,
        "notifications.findings": true,
        "export.journald": true,
        "export.evidence": "full",
      },
      contact: { name: "IT Security", email: "security@example.com", url: "https://intranet.example/security" },
      unknown: ["checks.watch_everything"],
    };
  }
  if (scenario === "managed-error") {
    return {
      ...NONE,
      error: "untrusted",
      detail: "/etc/bigman/policy.toml can be written by its group (mode 0664)",
    };
  }
  return NONE;
}

/** The settings in effect: `stored` with each locked field of `group` set to the policy's value. */
export function overlay<T extends object>(policy: PolicyStatus, group: string, stored: T): T {
  const out = { ...stored } as Record<string, unknown>;
  for (const [key, value] of Object.entries(policy.locks)) {
    const [g, field] = key.split(".");
    if (g === group && field !== undefined && field in out) out[field] = value;
  }
  return out as T;
}

/** What to store for an accepted request: locked fields keep the stored value. */
export function keepStored<T extends object>(policy: PolicyStatus, group: string, requested: T, stored: T): T {
  const out = { ...requested } as Record<string, unknown>;
  const old = stored as Record<string, unknown>;
  for (const key of Object.keys(policy.locks)) {
    const [g, field] = key.split(".");
    if (g === group && field !== undefined && field in out) out[field] = old[field];
  }
  return out as T;
}

/** Core's policy::refuse: the whole request is refused when it changes a locked setting. */
export function refusal<T extends object>(policy: PolicyStatus, group: string, current: T, requested: T): string | null {
  const now = current as Record<string, unknown>;
  const next = requested as Record<string, unknown>;
  const hit = Object.keys(policy.locks).filter((key) => {
    const [g, field] = key.split(".");
    return g === group && field !== undefined && JSON.stringify(now[field]) !== JSON.stringify(next[field]);
  });
  if (hit.length === 0) return null;
  const names = hit.map((k) => `“${LABEL[k] ?? k}”`);
  const joined = names.length === 1 ? names[0] : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1] ?? ""}`;
  return `${joined ?? ""} ${names.length === 1 ? "is" : "are"} set by your organization and cannot be changed here (${hit.join(", ")} in ${policy.path}). Nothing was changed.`;
}

