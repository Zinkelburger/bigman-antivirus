import { countByPlace, DaemonGate, PageHeader, SegmentedTabs } from "@/design";
import { useOpenItems } from "@/ipc";
import { CanariesView } from "./CanariesView";
import { FilesView } from "./FilesView";
import { HardeningView } from "./HardeningView";
import { RunningView } from "./RunningView";
import { SkillsView } from "./SkillsView";
import { StartupView } from "./StartupView";
import { UpdatesView } from "./UpdatesView";
import { useProtectView, type ProtectView } from "./store";

/**
 * One row of views, each a kind of thing Bigman checks and the place its
 * entries to review are decided: what runs on this computer (Running, Startup
 * files, AI skills), the files a scan flagged, settings and software
 * (Hardening, Updates), and the decoy files that say when something reads
 * them. Each tab says how many entries wait there. What was decided is a
 * record, so it is in Activity; audits by other tools are run from Inspect.
 */
const VIEWS: readonly { id: ProtectView; label: string }[] = [
  { id: "running", label: "Running" },
  { id: "startup", label: "Startup files" },
  { id: "skills", label: "AI skills" },
  { id: "files", label: "Files" },
  { id: "hardening", label: "Hardening" },
  { id: "updates", label: "Updates" },
  { id: "canaries", label: "Canaries" },
];

const BODY: Record<ProtectView, () => React.JSX.Element> = {
  running: RunningView,
  startup: StartupView,
  skills: SkillsView,
  files: FilesView,
  hardening: HardeningView,
  updates: UpdatesView,
  canaries: CanariesView,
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
