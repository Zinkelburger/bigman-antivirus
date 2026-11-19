import { formatTime, nowSeconds, signatureAge, WaitingIndicator } from "@/design";
import { DisconnectedError, useEvents, useHealth, useStatus } from "@/ipc";

/** What is running, the canary monitor if you set canaries up, how old the signatures are, and when the last entry was made. */
export function StatusStrip() {
  const health = useHealth();
  const status = useStatus();
  // The newest entry only; live pushes keep it current.
  const latest = useEvents(0, [], 1);
  const now = nowSeconds();
  const down = health.error instanceof DisconnectedError;
  const signatures = status.data?.signatures;
  const last = latest.data?.[0];
  return (
    <>
      <span className="inline-flex items-center gap-1.5">
        <span aria-hidden className={`size-2 rounded-full ${down ? "border border-ink-muted" : health.data ? "bg-calm" : "bg-rule-strong"}`} />
        {down ? "Background checks are not running" : health.data ? "Background checks running" : "Connecting…"}
      </span>
      {/* Canaries are optional: nothing is said about them until you set one up. */}
      {status.data && (status.data.monitor_expected || status.data.monitor) && (
        <span>{status.data.monitor ? "Canary files watched" : "Canary files not watched"}</span>
      )}
      {status.data && <span>{signatures ? `Signatures ${signatureAge(signatures.updated, now)}` : "No signatures yet"}</span>}
      {last && <span>Last entry {formatTime(last.at)}</span>}
      <WaitingIndicator />
    </>
  );
}
