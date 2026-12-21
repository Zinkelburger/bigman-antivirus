import { useEffect } from "react";
import { AppShell, Toaster, TransactionPreviewHost, useNavigate } from "@/design";
import { useLive, useOpenItems } from "@/ipc";
import { ActivityPage } from "@/features/activity/ActivityPage";
import { InspectPage } from "@/features/inspect/InspectPage";
import { NetworkPage } from "@/features/network/NetworkPage";
import { OverviewPage } from "@/features/overview/OverviewPage";
import { ProtectPage } from "@/features/protect/ProtectPage";
import { SetupPage } from "@/features/setup/SetupPage";
import { useGlobalKeys } from "./keyboard";
import { StatusStrip } from "./StatusStrip";
import { useShell, type ProtectView, type SetupView, type TabId } from "./store";
import { TABS } from "./tabs";
import { useUsage } from "./usage";

const PAGES: Record<TabId, () => React.JSX.Element> = {
  overview: OverviewPage,
  network: NetworkPage,
  activity: ActivityPage,
  inspect: InspectPage,
  protect: ProtectPage,
  setup: SetupPage,
};

export function App() {
  const { tab, setTab } = useShell();
  useGlobalKeys();
  useLive();
  useUsage();
  // Shared surfaces (a report's follow-up, a readiness step) reach Setup and Protect through this.
  useEffect(() => {
    const { openSetup, openProtect } = useShell.getState();
    useNavigate.setState({ openSetup: (view) => openSetup(view as SetupView | undefined), openProtect: (view, key) => openProtect(view as ProtectView, key) });
  }, []);
  // Entries to look at first: the same number as the top of Overview and the tray. The rest can wait, so it is not counted here.
  const first = useOpenItems().data?.filter((i) => i.important).length ?? 0;
  const tabs = TABS.map((t) => (t.id === "overview" && first > 0 ? { ...t, badge: first } : t));
  const Page = PAGES[tab];
  return (
    <>
      <AppShell tabs={tabs} active={tab} onSelect={setTab} statusStrip={<StatusStrip />}>
        <Page />
      </AppShell>
      <TransactionPreviewHost />
      <Toaster />
    </>
  );
}
