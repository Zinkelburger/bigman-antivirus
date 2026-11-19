import { useEffect } from "react";
import { AppShell, Toaster, TransactionPreviewHost, useNavigate } from "@/design";
import { useLive, useOpenItems } from "@/ipc";
import { ActivityPage } from "@/features/activity/ActivityPage";
import { InspectPage } from "@/features/inspect/InspectPage";
import { NetworkPage } from "@/features/network/NetworkPage";
import { OverviewPage } from "@/features/overview/OverviewPage";
import { ProtectPage } from "@/features/protect/ProtectPage";
import { SetupPage } from "@/features/setup/SetupPage";
import { TrafficPage } from "@/features/traffic/TrafficPage";
import { useGlobalKeys } from "./keyboard";
import { StatusStrip } from "./StatusStrip";
import { useShell, type ProtectView, type TabId } from "./store";
import { TABS } from "./tabs";

const PAGES: Record<TabId, () => React.JSX.Element> = {
  overview: OverviewPage,
  network: NetworkPage,
  traffic: TrafficPage,
  activity: ActivityPage,
  inspect: InspectPage,
  protect: ProtectPage,
  setup: SetupPage,
};

export function App() {
  const { tab, setTab } = useShell();
  useGlobalKeys();
  useLive();
  // Shared surfaces (a report's follow-up, a readiness step) reach Setup and Protect through this.
  useEffect(() => {
    const { openSetup, openProtect } = useShell.getState();
    useNavigate.setState({ openSetup, openProtect: (view, key) => openProtect(view as ProtectView, key) });
  }, []);
  // Entries to review: the same number as Overview's result line, the tray and notifications.
  const open = useOpenItems().data?.length ?? 0;
  const tabs = TABS.map((t) => (t.id === "overview" && open > 0 ? { ...t, badge: open } : t));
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
