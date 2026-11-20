// Synthetic fixture data for browser dev mode and component tests. Not real
// detections: names, paths and hashes are invented and labeled as such.
import type { ProtectionStatus, Report, ToolState } from "@/ipc";

export const NOW = Math.floor(Date.now() / 1000);
const minutes = (n: number) => NOW - n * 60;
const days = (n: number) => NOW - n * 86_400;

const TOOL_LIST: [string, string][] = [
  ["clamscan", "Known-malware file scanning"],
  ["freshclam", "Signature updates"],
  ["shellcheck", "Shell correctness checks"],
  ["bwrap", "Restricted execution"],
  ["strace", "Execution traces"],
  ["lynis", "System hardening audit"],
  ["osv-scanner", "Dependency vulnerability checks"],
  ["osqueryi", "System inventory"],
  ["yr", "YARA-X rules"],
  ["pdfid.py", "PDF triage"],
  ["pdf-parser.py", "PDF structural inspection"],
  ["pdfinfo", "PDF metadata and links"],
  ["opensnitch-ui", "Application firewall interface"],
];

export function tools(missing: string[]): ToolState[] {
  return TOOL_LIST.map(([name, purpose]) => ({ name, purpose, available: !missing.includes(name) }));
}

export function report(overrides: Partial<Report>): Report {
  return {
    id: "3f6c2a1e-0000-4000-8000-000000000001",
    created: minutes(42),
    kind: "File scan",
    subject: "/home/sam/Downloads",
    sha256: null,
    findings: [],
    coverage: {
      checked: ["ClamAV signature scan"],
      notes: [
        "ClamAV signature/heuristic scan of snapshots. At most 2,000 files, 64 MiB/file, 512 MiB total.",
        "214 file snapshots, 1.75 GiB.",
      ],
      skipped: [],
    },
    errors: [],
    details: "",
    ...overrides,
  };
}

export const scanWithFinding = report({
  findings: [
    {
      rule: "clamav.match",
      severity: "high",
      summary: "invoice-copy.zip in Downloads matches a ClamAV signature",
      evidence:
        "/home/sam/Downloads/invoice-copy.zip\nWin.Test.EICAR_HDB-1\nSHA-256 275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f",
      action:
        "If you did not expect this file, quarantine it: Bigman keeps a private recovery copy and you can restore it later.",
    },
  ],
});

export const scanIncomplete = report({
  coverage: {
    checked: ["ClamAV signature scan"],
    notes: ["ClamAV signature/heuristic scan of snapshots."],
    skipped: [
      {
        what: "/home/sam/Downloads/backup.tar",
        why: "limit_reached",
        detail: "Expected a regular file no larger than 67108864 bytes",
      },
    ],
  },
});

export const statusScenarios: Record<string, ProtectionStatus> = {
  findings: {
    checked_at: NOW,
    downloads: "/home/sam/Downloads",
    receipt_hook: null,
    services: false,
    login: { daemon: "off", update: "off", packaged: true, own_units: false },
    tools: tools(["lynis", "osv-scanner", "osqueryi", "yr", "pdfid.py", "pdf-parser.py"]),
    signatures: { updated: minutes(300), location: "/home/sam/.local/share/bigman/signatures", stale: false },
    monitor_expected: true,
    monitor: {
      updated: NOW - 2,
      pid: 4121,
      watched: 1,
      configured: 1,
      errors: [],
      watched_ids: ["8d0c7e55-0000-4000-8000-000000000002"],
      helper: { connected: false, watched_ids: [], errors: [] },
    },
    last_scan: scanWithFinding,
  },
  calm: {
    checked_at: NOW,
    downloads: "/home/sam/Downloads",
    receipt_hook: null,
    services: false,
    login: { daemon: "off", update: "off", packaged: true, own_units: false },
    tools: tools([]),
    signatures: { updated: minutes(180), location: "/home/sam/.local/share/bigman/signatures", stale: false },
    monitor_expected: true,
    monitor: {
      updated: NOW - 1,
      pid: 4121,
      watched: 2,
      configured: 2,
      errors: [],
      watched_ids: [],
      helper: { connected: false, watched_ids: [], errors: [] },
    },
    last_scan: report({}),
  },
  incomplete: {
    checked_at: NOW,
    downloads: "/home/sam/Downloads",
    receipt_hook: null,
    services: false,
    login: { daemon: "off", update: "off", packaged: true, own_units: false },
    tools: tools(["shellcheck", "strace"]),
    // The daily download has been failing: signatures are older than the threshold.
    signatures: { updated: days(5), location: "/home/sam/.local/share/bigman/signatures", stale: true },
    // Canaries are set up here and the monitor is not running.
    monitor_expected: true,
    monitor: null,
    last_scan: scanIncomplete,
  },
  empty: {
    checked_at: NOW,
    downloads: "/home/sam/Downloads",
    receipt_hook: null,
    services: false,
    login: { daemon: "off", update: "off", packaged: true, own_units: false },
    tools: tools(TOOL_LIST.map(([name]) => name)),
    signatures: null,
    // Nobody set up a canary: nothing is said about the monitor.
    monitor_expected: false,
    monitor: null,
    last_scan: null,
  },
};

/** A checkup result like the daemon returns for `doctor`. */
export function checkup(): Report {
  return report({
    id: `3f6c2a1e-0000-4000-8000-${String(Date.now()).slice(-12).padStart(12, "0")}`,
    created: Math.floor(Date.now() / 1000),
    kind: "Security checkup",
    subject: "Local Linux workstation",
    findings: [
      {
        rule: "tool.missing",
        severity: "info",
        summary: "lynis is not installed",
        evidence: "System hardening audit",
        action: "Open Setup for an installation plan. Optional tools are not required for unrelated features.",
      },
    ],
    coverage: {
      checked: ["Optional tools", "Signature freshness", "Canary monitor heartbeat", "Git credential storage"],
      notes: ["Read-only local tool and configuration check. Listening sockets are inventory, not findings."],
      skipped: [],
    },
  });
}

/** Report history, newest first, for the Overview's life list. */
export function history(scenario: string): Report[] {
  const at = (minutesAgo: number) => NOW - minutesAgo * 60;
  const scans = Array.from({ length: 6 }, (_, i) =>
    report({ id: `3f6c2a1e-0000-4000-8000-1000000000${i}`, created: at(42 + i * 1_440) }),
  );
  const latestScan = scenario === "findings" ? scanWithFinding : scenario === "incomplete" ? scanIncomplete : scans[0];
  return [
    report({
      id: "3f6c2a1e-0000-4000-8000-200000000001",
      created: at(8),
      kind: "Installer inspection",
      subject: "/home/sam/Downloads/install-tool.sh",
      sha256: "4397ea1f9014f4ae085fb4f108db3aaa16f00d5711ff5070fb36d4117b18f87e",
      details: '#!/bin/sh\necho "Installing example tool"\ncurl -fsSL https://example.org/tool.tar.gz -o /tmp/tool.tar.gz\ncurl -fsSL https://example.org/setup.sh | sh\nsudo install -m 0755 /tmp/tool /usr/local/bin/tool',
      coverage: { checked: ["Capability rules"], notes: ["Static capability rules only. No code was executed."], skipped: [] },
      findings:
        scenario === "calm"
          ? []
          : [
              {
                rule: "shell.execute-download",
                severity: "high",
                summary: "Downloads and executes code",
                evidence: "Line 4: curl -fsSL https://example.org/setup.sh | sh",
                action: "Save and inspect the exact downloaded bytes first.",
              },
            ],
    }),
    { ...(latestScan ?? scans[0]), created: at(42) } as Report,
    ...scans.slice(1),
  ];
}

const STARTUP_NOTE =
  "Records content, mode, owner and file capabilities of startup, scheduling, login, PAM, loader, kernel-module, udev, SSH, name-resolution and desktop-handler files. A list marked as known is what was there, not proof of trust; it does not identify the writer.";

/** A startup-file comparison as the daemon's schedule leaves it, per scenario. */
export function startupReport(scenario: string, id: string, created: number): Report {
  const entry = (path: string, category: string, owner: string) => ({
    rule: "persistence.initial",
    severity: "info" as const,
    summary: `Recorded: ${category}`,
    evidence: `${path}\n${category}\n${owner}\nmode 0644, owner 0:0`,
    action: "Look through it before you mark the list as known.",
  });
  const base = {
    id,
    created,
    kind: "Persistence changes",
    subject: "Startup and system configuration",
    sha256: "be520ca2629ea1612ce896eed9204eea4b15eee54f3ea2ffeb232fd4f28ad779",
    details: "",
    errors: [] as string[],
  };
  const checked = ["Startup and configuration files", "Package attribution (rpm)"];
  if (scenario === "calm") {
    return { ...base, findings: [], coverage: { checked, notes: [STARTUP_NOTE], skipped: [] } };
  }
  if (scenario === "incomplete") {
    return {
      ...base,
      findings: [],
      errors: ["/etc/sudoers.d: permission denied"],
      coverage: { checked, notes: [STARTUP_NOTE], skipped: [{ what: "/etc/sudoers.d", why: "permission_denied", detail: "Readable only by root; needs the optional helper." }] },
    };
  }
  return {
    ...base,
    findings: [
      {
        rule: "persistence.shadowed-command",
        severity: "review",
        summary: "~/.local/bin/sudo would run instead of /usr/bin/sudo",
        evidence: "/home/sam/.local/bin/sudo\nprograms on your PATH\nNot owned by any package\nmode 0755, owner 1000:1000",
        action: "A command in your own folders that has the name of a system one runs in its place. Remove it unless you put it there on purpose.",
      },
      entry("/etc/systemd/system/multi-user.target.wants/sshd.service", "systemd unit", "Owned by openssh-server-10.0p1-5.fc44, matches the package"),
      entry("/home/sam/.config/autostart/nextcloud.desktop", "autostart entry", "Not owned by any package"),
      entry("/home/sam/.bashrc", "shell profile or environment", "Not owned by any package"),
      entry("/etc/pam.d/sudo", "PAM authentication", "Owned by sudo-1.9.17-10.p2.fc44 (a configuration file), matches the package"),
      entry("/etc/cron.daily/logrotate", "cron job", "Owned by logrotate-3.22.0-4.fc44, matches the package"),
      entry("/home/sam/.ssh/authorized_keys", "SSH keys that can log in", "Not owned by any package"),
      entry("/etc/ld.so.conf.d/pipewire-jack-x86_64.conf", "loader configuration", "Owned by pipewire-jack-audio-connection-kit-libs-1.4.9-1.fc44, matches the package"),
    ],
    coverage: { checked, notes: [STARTUP_NOTE, "Nothing is marked as known yet. Look through this list before you mark it as known."], skipped: [] },
  };
}
