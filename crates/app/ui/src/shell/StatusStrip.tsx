import { ActionButton, formatTime, readinessLeft, WaitingIndicator } from "@/design";
import { DisconnectedError, useEvents, useExport, useHealth, usePolicy, useReadiness } from "@/ipc";
import { useShell } from "./store";

/**
 * What is running, whether Bigman is ready (and, if not, how much is left, as a
 * way into Setup), whether an organization manages it or records are sent to a
 * log collector, and when the last entry was made. Signatures, tools and the canary monitor are readiness: Setup has
 * them, so they are not repeated here.
 */
export function StatusStrip() {
  const health = useHealth();
  const readiness = useReadiness();
  const policy = usePolicy().data;
  const sent = useExport();
  const openSetup = useShell((s) => s.openSetup);
  // The newest entry only; live pushes keep it current.
  const latest = useEvents(0, [], 1);
  const down = health.error instanceof DisconnectedError;
  const left = readiness.data ? readinessLeft(readiness.data) : null;
  const last = latest.data?.[0];
  const managedBy = policy?.managed ? (policy.contact.name ?? "your organization") : null;
  const sending = (sent.data?.sinks.length ?? 0) > 0;
  const crowded = (managedBy !== null || sending) && left !== null && left > 0;
  return (
    <>
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap">
        <span aria-hidden className={`size-2 rounded-full ${down ? "border border-ink-muted" : health.data ? "bg-calm" : "bg-rule-strong"}`} />
        {down ? "Background checks are not running" : health.data ? "Background checks running" : "Connecting…"}
      </span>
      {!down && left !== null && (
        left === 0 ? (
          <span className="whitespace-nowrap">Ready</span>
        ) : (
          <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={() => openSetup()}>
            {left === 1 ? "1 thing left to set up" : `${String(left)} things left to set up`}
          </ActionButton>
        )
      )}
      {/* That records leave is said wherever you are, whoever turned it on. */}
      {(managedBy ?? sending) && (
        <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={() => openSetup("leaves")}>
          {managedBy ? `Managed by ${managedBy}${sending ? " · records sent" : ""}` : "Records sent to a log collector"}
        </ActionButton>
      )}
      {/* The least needed item gives way first when four do not fit the smallest window. */}
      {last && <span className={`whitespace-nowrap ${crowded ? "max-[1099px]:hidden" : ""}`}>Last entry {formatTime(last.at)}</span>}
      <WaitingIndicator />
    </>
  );
}
