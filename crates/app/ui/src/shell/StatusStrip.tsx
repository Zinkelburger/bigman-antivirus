import { ActionButton, formatTime, readinessLeft, WaitingIndicator } from "@/design";
import { DisconnectedError, useEvents, useHealth, usePolicy, useReadiness } from "@/ipc";
import { useShell } from "./store";

/**
 * What is running, whether Bigman is ready (and, if not, how much is left, as a
 * way into Setup), whether an organization manages it, and when the last entry
 * was made. Signatures, tools and the canary monitor are readiness: Setup has
 * them, so they are not repeated here.
 */
export function StatusStrip() {
  const health = useHealth();
  const readiness = useReadiness();
  const policy = usePolicy().data;
  const openSetup = useShell((s) => s.openSetup);
  // The newest entry only; live pushes keep it current.
  const latest = useEvents(0, [], 1);
  const down = health.error instanceof DisconnectedError;
  const left = readiness.data ? readinessLeft(readiness.data) : null;
  const last = latest.data?.[0];
  const managedBy = policy?.managed ? (policy.contact.name ?? "your organization") : null;
  return (
    <>
      <span className="inline-flex items-center gap-1.5">
        <span aria-hidden className={`size-2 rounded-full ${down ? "border border-ink-muted" : health.data ? "bg-calm" : "bg-rule-strong"}`} />
        {down ? "Background checks are not running" : health.data ? "Background checks running" : "Connecting…"}
      </span>
      {!down && left !== null && (
        left === 0 ? (
          <span>Ready</span>
        ) : (
          <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={openSetup}>
            {left === 1 ? "1 thing left to set up" : `${String(left)} things left to set up`}
          </ActionButton>
        )
      )}
      {managedBy && (
        <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={openSetup}>
          Managed by {managedBy}
        </ActionButton>
      )}
      {last && <span>Last entry {formatTime(last.at)}</span>}
      <WaitingIndicator />
    </>
  );
}
