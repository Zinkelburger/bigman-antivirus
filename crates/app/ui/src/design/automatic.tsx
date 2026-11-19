// What the daemon does without being asked, each with its switch: the Downloads
// and project watches and the daily updates check. Setup and the first-run note
// on Overview show the same switches. A switch the organization's policy sets
// is shown in its real state, disabled, with LOCKED_NOTE; the first-run note
// leaves it out instead of offering it.
import { usePolicy, useLocked, usePreferences, useSetPreferences, type Preferences } from "@/ipc";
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
      "Each new file in Downloads is checked once it finishes downloading. It is only read: nothing is moved, deleted or opened. When off, check a file yourself from Inspect.",
  },
  {
    key: "watch_projects",
    label: "Check new project folders",
    description:
      "A folder cloned or unpacked into ~/Projects, ~/src, ~/code or Downloads is checked for what it would run when opened. Nothing in it is run. When off, check a folder yourself from Inspect.",
  },
  {
    key: "check_updates",
    label: "Check for security updates",
    description:
      "Once a day and two minutes after package changes. Downloads your distribution's security data and CISA's list of exploited vulnerabilities; no package list is sent. When off, check from Protect › Updates.",
  },
];

function joined(words: string[]): string {
  return words.length < 2 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1] ?? ""}`;
}

export function AutomaticChecks({ disabled, hideLocked = false }: { disabled: boolean; hideLocked?: boolean }) {
  const prefs = usePreferences();
  const save = useSetPreferences();
  const policy = usePolicy();
  const locked = useLocked();
  if (disabled) return <p className="m-0 text-small text-ink-muted">Shown once background checks are running.</p>;
  if (prefs.isPending || locked === null) return <Skeleton shape="rows" count={3} />;
  if (prefs.isError) return <IncompleteNotice title="These settings could not be loaded" errors={[prefs.error.message]} />;
  const current = prefs.data;
  const isLocked = (key: keyof Preferences) => locked.has(`checks.${key}`);
  const shown = hideLocked ? SWITCHES.filter((s) => !isLocked(s.key)) : SWITCHES;
  const left = SWITCHES.filter((s) => hideLocked && isLocked(s.key)).map((s) => `${s.label} (${current[s.key] ? "on" : "off"})`);
  return (
    <div className="flex max-w-[40rem] flex-col gap-3">
      {shown.map((s) => (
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
      {hideLocked && (policy.data?.managed || left.length > 0) && (
        <p className="m-0 max-w-[56ch] text-small text-ink-muted">
          Your organization manages Bigman on this computer
          {left.length > 0 ? `. It set ${joined(left)}, so ${left.length === 1 ? "that is" : "those are"} not offered here` : ""}. Setup
          › Managed by your organization says what it fixes and what is sent.
        </p>
      )}
      {save.isError && <IncompleteNotice title="The change was not saved" errors={[save.error.message]} />}
    </div>
  );
}
