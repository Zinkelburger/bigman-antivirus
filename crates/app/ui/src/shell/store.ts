import { create } from "zustand";
import { useDrilldown } from "@/design";

/** Protect's sub-views: where each kind of entry to review is decided. */
export type ProtectView = "running" | "startup" | "skills" | "files" | "hardening" | "updates" | "canaries";

/** Setup's three views: what Bigman needs, how it behaves, and what goes to anyone else. */
export type SetupView = "readiness" | "settings" | "leaves";

/** Activity's two lists: what Bigman entered, and what was decided about it. */
export type ActivityView = "entries" | "decisions";

export const TAB_IDS = ["overview", "network", "activity", "inspect", "protect", "setup"] as const;
export type TabId = (typeof TAB_IDS)[number];

export type Range = "5m" | "1h" | "24h" | "7d";

/** UI-only state. Data lives in TanStack Query; nothing here is persisted by the daemon. */
interface ShellStore {
  tab: TabId;
  range: Range;
  /** Activity shows only entries to review (open items). */
  openOnly: boolean;
  /** Which of Activity's lists is open; it survives switching tabs. */
  activityView: ActivityView;
  setActivityView: (view: ActivityView) => void;
  /**
   * The open Protect sub-view; it survives switching tabs. Null until one is
   * chosen: Protect then opens the first view with entries to review.
   */
  protectView: ProtectView | null;
  setProtectView: (view: ProtectView) => void;
  /**
   * The row, skill or suggestion a Protect sub-view opens in its drill-down
   * when it next shows, so an entry to review lands where it is decided.
   */
  protectDetail: { view: ProtectView; key: string } | null;
  /** Overview's tiles and entries to review open a Protect sub-view directly, at one thing when given. */
  openProtect: (view: ProtectView, key?: string) => void;
  /** Which of Setup's views is open; it survives switching tabs. */
  setupView: SetupView;
  setSetupView: (view: SetupView) => void;
  /** Setup, at one of its views: the readiness checklist unless another is named. */
  openSetup: (view?: SetupView) => void;
  takeProtectDetail: () => void;
  /** Overview shows everything under its lead: checks, all entries, recent activity. Remembered between launches. */
  overviewMore: boolean;
  setOverviewMore: (more: boolean) => void;
  setTab: (tab: TabId) => void;
  setOpenOnly: (on: boolean) => void;
  setRange: (range: Range) => void;
}

const MORE = "bigman.overview-more";

export const useShell = create<ShellStore>((set) => ({
  tab: "overview",
  range: "24h",
  openOnly: false,
  activityView: "entries",
  setActivityView: (activityView) => {
    useDrilldown.getState().close();
    set({ activityView });
  },
  protectView: null,
  protectDetail: null,
  // Moving on by hand drops a drill-down another tab asked for and was not shown yet.
  setProtectView: (protectView) => set({ protectView, protectDetail: null }),
  openProtect: (protectView, key) => {
    useDrilldown.getState().close();
    set({ tab: "protect", protectView, protectDetail: key === undefined ? null : { view: protectView, key } });
  },
  takeProtectDetail: () => set({ protectDetail: null }),
  setupView: "readiness",
  setSetupView: (setupView) => set({ setupView }),
  // Called from buttons, which pass their click event: only a view's name counts.
  openSetup: (view) => {
    useDrilldown.getState().close();
    set({ tab: "setup", protectDetail: null, setupView: view === "settings" || view === "leaves" ? view : "readiness" });
    requestAnimationFrame(() => document.querySelector<HTMLElement>("main h1")?.focus());
  },
  // Asking for the entries to review means the entries list, whichever was open.
  setOpenOnly: (openOnly) => set(openOnly ? { openOnly, activityView: "entries" } : { openOnly }),
  overviewMore: localStorage.getItem(MORE) === "1",
  setOverviewMore: (overviewMore) => {
    localStorage.setItem(MORE, overviewMore ? "1" : "0");
    set({ overviewMore });
  },
  setTab: (tab) => {
    // A drill-down belongs to the tab that opened it.
    useDrilldown.getState().close();
    set({ tab, protectDetail: null });
  },
  setRange: (range) => set({ range }),
}));
