import { create } from "zustand";
import { useDrilldown } from "@/design";

/**
 * Protect's sub-views, in two groups: where entries to review are decided
 * (running … updates), then records and tools (decisions, canaries, audits).
 */
export type ProtectView = "running" | "startup" | "skills" | "files" | "hardening" | "updates" | "decisions" | "canaries" | "audits";

export const TAB_IDS = ["overview", "network", "traffic", "activity", "inspect", "protect", "setup"] as const;
export type TabId = (typeof TAB_IDS)[number];

export type Range = "5m" | "1h" | "24h" | "7d";

/** UI-only state. Data lives in TanStack Query; nothing here is persisted by the daemon. */
interface ShellStore {
  tab: TabId;
  range: Range;
  /** Activity shows only entries to review (open items). */
  openOnly: boolean;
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
  /** Setup's readiness checklist, focused: where every "steps left" leads. */
  openSetup: () => void;
  takeProtectDetail: () => void;
  setTab: (tab: TabId) => void;
  setOpenOnly: (on: boolean) => void;
  setRange: (range: Range) => void;
}

export const useShell = create<ShellStore>((set) => ({
  tab: "overview",
  range: "24h",
  openOnly: false,
  protectView: null,
  protectDetail: null,
  // Moving on by hand drops a drill-down another tab asked for and was not shown yet.
  setProtectView: (protectView) => set({ protectView, protectDetail: null }),
  openProtect: (protectView, key) => {
    useDrilldown.getState().close();
    set({ tab: "protect", protectView, protectDetail: key === undefined ? null : { view: protectView, key } });
  },
  takeProtectDetail: () => set({ protectDetail: null }),
  openSetup: () => {
    useDrilldown.getState().close();
    set({ tab: "setup", protectDetail: null });
    requestAnimationFrame(() => document.getElementById("readiness")?.focus());
  },
  setOpenOnly: (openOnly) => set({ openOnly }),
  setTab: (tab) => {
    // A drill-down belongs to the tab that opened it.
    useDrilldown.getState().close();
    set({ tab, protectDetail: null });
  },
  setRange: (range) => set({ range }),
}));
