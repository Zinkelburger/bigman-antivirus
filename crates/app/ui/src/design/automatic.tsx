// What the daemon does without being asked that can be turned off, each with
// its switch: the Downloads and project watches, the two daily downloads
// (security data and malware signatures) and the look-up after an install. Setup shows them. A switch the
// organization's policy sets is shown as its state, with LOCKED_NOTE.
import { useLocked, usePreferences, useSetPreferences, type Preferences } from "@/ipc";
import { IncompleteNotice } from "./components/IncompleteNotice";
import { Skeleton } from "./components/Skeleton";
import { Toggle } from "./components/Toggle";

/** Beside every setting an organization's policy fixes. */
export const LOCKED_NOTE = "Set by your organization";

export const SWITCHES: readonly { key: keyof Preferences; label: string; description: string }[] = [
  {
    key: "watch_downloads",
    label: "Check new downloads",
    description:
      "Each new file in Downloads is checked once it finishes downloading, and the files already there are scanned once when the first malware signatures arrive. It is only read: nothing is moved, deleted or opened. When off, check a file yourself from Inspect.",
  },
  {
    key: "watch_projects",
    label: "Check new project folders",
    description:
      "A folder cloned or unpacked into ~/Projects, ~/src, ~/code or Downloads is checked for what it would run when opened. Nothing in it is run. When off, check a folder yourself from Inspect.",
  },
  {
    key: "check_installs",
    label: "Check packages after an install",
    description:
      "When npm, pip, cargo and the like or an editor installed something, it is looked up in public lists of malicious packages and extensions. The lists (about 55 MB) are downloaded then, at most once a day; no name is sent. When off, run bigman inventory --check yourself.",
  },
  {
    key: "check_updates",
    label: "Check for security updates",
    description:
      "Once a day and two minutes after package changes. Downloads your distribution's security data and CISA's list of exploited vulnerabilities; no package list is sent. When off, check from Protect › Updates.",
  },
  {
    key: "update_signatures",
    label: "Update malware signatures",
    description:
      "Once a day, once ClamAV is installed. Downloads ClamAV's public signature files into Bigman's private folder; nothing is sent. When off, download them yourself from Setup › Readiness.",
  },
];

export function AutomaticChecks({ disabled }: { disabled: boolean }) {
  const prefs = usePreferences();
  const save = useSetPreferences();
  const locked = useLocked();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (prefs.isPending || locked === null) return <Skeleton shape="rows" count={3} />;
  if (prefs.isError) return <IncompleteNotice title="These settings could not be loaded" errors={[prefs.error.message]} />;
  const current = prefs.data;
  const isLocked = (key: keyof Preferences) => locked.has(`checks.${key}`);
  return (
    <div className="flex max-w-[40rem] flex-col gap-3">
      {SWITCHES.map((s) => (
        <Toggle
          key={s.key}
          label={s.label}
          description={s.description}
          checked={current[s.key]}
          disabled={save.isPending}
          lockedBy={isLocked(s.key) ? LOCKED_NOTE : undefined}
          onChange={(checked) => save.mutate({ ...current, [s.key]: checked })}
        />
      ))}
      {save.isError && <IncompleteNotice title="The change was not saved" errors={[save.error.message]} />}
    </div>
  );
}
