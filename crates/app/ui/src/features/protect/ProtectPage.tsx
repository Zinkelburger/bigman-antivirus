import { countByPlace, DaemonGate, PageHeader, SegmentedTabs } from "@/design";
import { useOpenItems } from "@/ipc";
import { AuditsView } from "./AuditsView";
import { CanariesView } from "./CanariesView";
import { DecisionsView } from "./DecisionsView";
import { FilesView } from "./FilesView";
import { HardeningView } from "./HardeningView";
import { RunningView } from "./RunningView";
import { SkillsView } from "./SkillsView";
import { StartupView } from "./StartupView";
import { UpdatesView } from "./UpdatesView";
import { useProtectView, type ProtectView } from "./store";

const TO_REVIEW = "To review";
const RECORDS = "Records and tools";

/**
 * Two groups, by the question each view answers. "To review": what runs on
 * this computer (Running, Startup files, AI skills), the files a scan flagged,
 * and settings and software (Hardening, Updates); each says how many entries
 * wait there and is where they are decided. "Records and tools": what was
 * decided, decoys, and upstream audits; nothing there waits for you.
 */
const VIEWS: readonly { id: ProtectView; label: string; group: string }[] = [
  { id: "running", label: "Running", group: TO_REVIEW },
  { id: "startup", label: "Startup files", group: TO_REVIEW },
  { id: "skills", label: "AI skills", group: TO_REVIEW },
  { id: "files", label: "Files", group: TO_REVIEW },
  { id: "hardening", label: "Hardening", group: TO_REVIEW },
  { id: "updates", label: "Updates", group: TO_REVIEW },
  { id: "decisions", label: "Decisions", group: RECORDS },
  { id: "canaries", label: "Canaries", group: RECORDS },
  { id: "audits", label: "Audits", group: RECORDS },
];

const BODY: Record<ProtectView, () => React.JSX.Element> = {
  running: RunningView,
  startup: StartupView,
  skills: SkillsView,
  files: FilesView,
  hardening: HardeningView,
  updates: UpdatesView,
  decisions: DecisionsView,
  canaries: CanariesView,
  audits: AuditsView,
};

export function ProtectPage() {
  // How many entries to review each sub-view holds: the open items decided there.
  const counts: Partial<Record<ProtectView, number>> = countByPlace(useOpenItems().data ?? []);
  // Until a view is chosen, Protect opens where something waits.
  const first = VIEWS.find((v) => counts[v.id])?.id ?? "running";
  const { view, setView } = useProtectView(first);
  const Body = BODY[view];
  const tabs = VIEWS.map((v) => ({ ...v, count: counts[v.id] }));
  return (
    <>
      <PageHeader title="Protect" />
      <SegmentedTabs label="Protect" tabs={tabs} active={view} onSelect={setView} />
      <div role="tabpanel" aria-label={VIEWS.find((v) => v.id === view)?.label} className="px-6 py-5">
        <DaemonGate>
          <Body />
        </DaemonGate>
      </div>
    </>
  );
}
