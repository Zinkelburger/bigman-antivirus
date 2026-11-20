// Timeline events from the daemon as life-list occurrences, and the drill-down
// for one event. Any SourceId renders; a new source needs no change here.
import {
  BellRing,
  Box,
  Building2,
  Cpu,
  Download,
  Fence,
  FolderDown,
  FolderGit2,
  Globe,
  KeyRound,
  ListChecks,
  Package,
  Puzzle,
  Radio,
  Rocket,
  ShieldAlert,
  ShieldBan,
  Sparkles,
  Upload,
  type LucideIcon,
} from "lucide-react";
import { useOpenItems, useRules, type Event, type SourceId } from "@/ipc";
import { EvidenceBlock } from "./components/EvidenceBlock";
import { KeyValue } from "./components/KeyValue";
import { SeverityBadge } from "./components/SeverityBadge";
import { formatDate, formatTime, plural } from "./format";
import { useState } from "react";
import { ClosedBar, decisionOwner, decisionPanel, DecisionFor, MarkReviewed, useOpenItemFor, type DecisionOwner, type OnDecide } from "./attention";
import { DecisionInFooter } from "./report-actions";
import { AboutRule } from "./report";
import { ReceiptById } from "./receipt";
import { ReportById } from "./report-by-id";
import type { Occurrence } from "./timeline";

/** Chip and drill-down names. A source without one shows its id. */
const SOURCE_LABEL: Partial<Record<SourceId, string>> = {
  network: "Network",
  listener: "Listeners",
  receipt: "Packages",
  startup: "Startup",
  canary: "Canaries",
  denial: "Denials",
  flatpak: "Flatpak",
  container: "Containers",
  scan: "Checks",
  download: "Downloads",
  project: "Projects",
  advisory: "Advisories",
  extension: "Extensions",
  import: "Imported",
  ssh: "SSH",
  skill: "AI skills",
  running: "Running system",
  hardening: "Hardening",
  policy: "Organization",
};

const SOURCE_ICON: Partial<Record<SourceId, LucideIcon>> = {
  network: Globe,
  listener: Radio,
  receipt: Package,
  startup: Rocket,
  canary: BellRing,
  denial: ShieldBan,
  flatpak: Box,
  container: Box,
  scan: ListChecks,
  download: FolderDown,
  project: FolderGit2,
  advisory: ShieldAlert,
  extension: Puzzle,
  import: Download,
  ssh: KeyRound,
  skill: Sparkles,
  running: Cpu,
  hardening: Fence,
  policy: Building2,
};

export function sourceLabel(source: SourceId): string {
  return SOURCE_LABEL[source] ?? source;
}

export function eventOccurrence(e: Event): Occurrence {
  return {
    id: String(e.id),
    key: e.key,
    at: e.at,
    summary: e.summary,
    source: sourceLabel(e.source),
    icon: SOURCE_ICON[e.source] ?? Upload,
    severity: e.severity,
    seenBefore: e.seen_before,
    firstAt: e.first_at,
  };
}

/**
 * One event: what was found and its evidence (its report when it has one,
 * otherwise what was seen), then, while its item is open, what closes it, in
 * the bar at the foot. A Protect view's own panel for the thing takes the
 * whole panel when that view has provided one, so the decision is made here
 * rather than a tab away.
 */
export function EventPanel({ event, onDecide }: { event: Event; onDecide?: OnDecide | undefined }) {
  const rule = useRules().data?.find((r) => r.id === event.rule);
  const item = useOpenItemFor(event);
  const openItems = useOpenItems().data;
  const [reviewable, setReviewable] = useState(false);
  if (item?.decide === "looked" && !reviewable) setReviewable(true);
  // The thing's own panel stays once shown: after its decision the item is no
  // longer open, and the panel is what says the decision was made.
  const [owner, setOwner] = useState<DecisionOwner | null>(null);
  const found = owner === null && item ? decisionOwner(item) : null;
  if (found) setOwner(found);
  if (owner) return decisionPanel(owner);
  // Once Mark as reviewed was offered here its bar stays, to say it was done and offer Take back.
  const decision =
    item && item.decide !== "looked" ? (
      <DecisionFor item={item} onDecide={onDecide} />
    ) : reviewable ? (
      <MarkReviewed event={event} />
    ) : event.severity !== "info" && openItems !== undefined ? (
      // Rated and not waiting: what was decided about it, with the way back.
      <ClosedBar source={event.source} itemKey={event.key} />
    ) : null;
  if (event.link?.kind === "report" || event.link?.kind === "receipt") {
    return (
      <div className="flex min-h-full flex-col gap-5">
        {/* The panel's foot carries the decision, so the report does not offer it a second time. */}
        <DecisionInFooter value={decision !== null}>
          {event.link.kind === "report" ? <ReportById id={event.link.id} /> : <ReceiptById id={event.link.id} />}
        </DecisionInFooter>
        {decision}
      </div>
    );
  }
  return (
    <div className="flex min-h-full flex-col gap-4">
      {/* The panel title is the entry's sentence; the badge says how it is rated. */}
      {event.severity !== "info" && (
        <div>
          <SeverityBadge severity={event.severity} />
        </div>
      )}
      <KeyValue
        items={[
          { label: "Noticed by", value: sourceLabel(event.source) },
          { label: "When", value: `${formatDate(event.at)}, ${formatTime(event.at)}` },
          {
            label: "First seen",
            value:
              event.seen_before === 0
                ? "This time"
                : `${formatDate(event.first_at)}; seen ${plural(event.seen_before, "time")} before`,
          },
        ]}
      />
      {event.evidence && <EvidenceBlock text={event.evidence} label="Evidence" />}
      {rule && (
        <section>
          <h3 className="m-0 mb-1 text-small font-semibold text-ink-muted">What you can do</h3>
          <p className="m-0 max-w-[56ch] text-ink">{rule.remediation}</p>
        </section>
      )}
      {event.rule && <AboutRule id={event.rule} />}
      {decision}
    </div>
  );
}
