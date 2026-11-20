// Said on the pages where records are made, whenever they are also written for
// a log collector: Activity, the feed itself, and Inspect, whose flagged lines
// travel as evidence. Nothing shows while sending is off.
import { useExport, usePolicy } from "@/ipc";
import { ActionButton } from "./components/ActionButton";
import { useNavigate } from "./navigate";

const RATED = { info: "", review: " rated Review or High", high: " rated High" } as const;

export function SendingNote({ about }: { about: "entries" | "inspections" }) {
  const state = useExport().data;
  const policy = usePolicy().data;
  const openSetup = useNavigate((n) => n.openSetup);
  if (!state || state.sinks.length === 0) return null;
  const { settings } = state;
  const whose = policy?.managed ? `${policy.contact.name ?? "your organization"}'s` : "a";
  const evidence = settings.evidence === "none" ? "" : ", with the lines it flagged,";
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-small text-ink-muted">
      <span>
        {about === "entries"
          ? `Every entry here${RATED[settings.min_severity]}, and what you decide about it, is also written for ${whose} log collector.`
          : `An inspection's entry${RATED[settings.min_severity]}${evidence} is also written for ${whose} log collector.`}
      </span>
      <ActionButton variant="quiet" className="h-6 px-1.5 text-small" onClick={() => openSetup("leaves")}>
        What is sent
      </ActionButton>
    </div>
  );
}
