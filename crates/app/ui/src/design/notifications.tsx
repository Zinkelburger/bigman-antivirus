import { Lock } from "lucide-react";
import { useRef, type KeyboardEvent } from "react";
import { useLocked, useNotifications, useSetNotifications, type NotificationSettings } from "@/ipc";
import { LOCKED_NOTE } from "./automatic";
import { ActionButton } from "./components/ActionButton";
import { formatTime, nowSeconds } from "./format";

/** How much interrupts you. Setup has a switch for each category behind these. */
export type NotificationLevel = "quiet" | "important" | "everything";

const LEVELS: readonly { id: NotificationLevel; label: string; means: string }[] = [
  { id: "quiet", label: "Quiet", means: "Nothing pops up. Entries wait here." },
  {
    id: "important",
    label: "Important only",
    means: "Pops up for a malware match, an installed package or extension known to be malicious, an opened decoy file, a new SSH key or an open container control port. The rest waits here.",
  },
  { id: "everything", label: "Everything", means: "Pops up for every finding, new connection, package change and denial. This can be a lot." },
];

type Category = keyof Omit<NotificationSettings, "paused_until">;

function categories(level: NotificationLevel): Record<Category, boolean> {
  const all = level === "everything";
  return { findings: level !== "quiet", minor_findings: all, new_connections: all, new_listeners: all, packages: all, denials: all };
}

const KEYS = Object.keys(categories("quiet")) as Category[];

/** The level these settings amount to; null for a mix of your own from Setup. */
export function notificationLevel(settings: NotificationSettings): NotificationLevel | null {
  return LEVELS.find(({ id }) => KEYS.every((k) => settings[k] === categories(id)[k]))?.id ?? null;
}

/**
 * What may interrupt you, in one choice, with a pause beside it. It leads
 * Overview, so turning Bigman down is always easier than quitting it.
 */
export function NotificationControl() {
  const settings = useNotifications().data;
  const locked = useLocked();
  const save = useSetNotifications();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  if (!settings || locked === null) return null;
  const level = notificationLevel(settings);
  const now = nowSeconds();
  const paused = settings.paused_until !== null && settings.paused_until > now ? settings.paused_until : null;
  const fixed = (id: NotificationLevel) => KEYS.some((k) => settings[k] !== categories(id)[k] && locked.has(`notifications.${k}`));
  const choose = (id: NotificationLevel) => {
    if (id !== level && !fixed(id)) save.mutate({ ...settings, ...categories(id) });
  };
  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const step = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = (index + step + LEVELS.length) % LEVELS.length;
    const to = LEVELS[next];
    if (!to || fixed(to.id)) return;
    refs.current[next]?.focus();
    choose(to.id);
  };
  const focusable = Math.max(0, LEVELS.findIndex((l) => l.id === level));
  return (
    <section aria-label="Notifications" className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span id="notification-level" className="text-body font-semibold text-ink">
          Notifications
        </span>
        <div role="radiogroup" aria-labelledby="notification-level" className="inline-flex rounded-control border border-rule-strong bg-surface p-0.5">
          {LEVELS.map((l, i) => {
            const on = l.id === level;
            return (
              <button
                key={l.id}
                ref={(el) => {
                  refs.current[i] = el;
                }}
                type="button"
                role="radio"
                aria-checked={on}
                tabIndex={i === focusable ? 0 : -1}
                disabled={save.isPending || (!on && fixed(l.id))}
                onClick={() => choose(l.id)}
                onKeyDown={(e) => onKeyDown(e, i)}
                className={`h-7 cursor-pointer rounded-control px-3 text-body whitespace-nowrap transition-colors duration-150 disabled:cursor-not-allowed ${on ? "bg-ink font-semibold text-surface" : "text-ink hover:bg-ground disabled:text-ink-muted"}`}
              >
                {l.label}
              </button>
            );
          })}
        </div>
        {level !== "quiet" &&
          (paused === null ? (
            <ActionButton variant="quiet" disabled={save.isPending} onClick={() => save.mutate({ ...settings, paused_until: now + 3_600 })}>
              Pause for 1 hour
            </ActionButton>
          ) : (
            <ActionButton variant="quiet" disabled={save.isPending} onClick={() => save.mutate({ ...settings, paused_until: null })}>
              Resume now
            </ActionButton>
          ))}
      </div>
      <p className="m-0 max-w-[80ch] text-small text-ink-muted" aria-live="polite">
        {paused !== null && level !== "quiet"
          ? `Paused until ${formatTime(paused)}. Nothing pops up until then.`
          : (LEVELS.find((l) => l.id === level)?.means ?? "Your own mix, chosen in Setup.")}
      </p>
      {KEYS.some((k) => locked.has(`notifications.${k}`)) && (
        <p className="m-0 flex items-center gap-1 text-small text-ink">
          <Lock aria-hidden size={13} strokeWidth={2} />
          Some of these are {LOCKED_NOTE.toLowerCase()}.
        </p>
      )}
      {save.isError && (
        <p role="alert" className="m-0 text-small text-ink">
          The change was not saved: {save.error.message}
        </p>
      )}
    </section>
  );
}
