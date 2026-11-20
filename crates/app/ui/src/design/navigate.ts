// Moving between tabs from inside a shared surface (a report's follow-up, a
// readiness step) without design/ depending on the shell: the shell registers
// these when it starts; until then they do nothing.
import { create } from "zustand";

export interface Navigate {
  /**
   * Setup: its readiness checklist, where every tool install and "steps left"
   * leads, or the view named ("settings", or "leaves" for what goes to anyone else).
   */
  openSetup: (view?: string) => void;
  /** A Protect sub-view, at one thing when `key` is given. */
  openProtect: (view: string, key?: string) => void;
}

export const useNavigate = create<Navigate>(() => ({
  openSetup: () => undefined,
  openProtect: () => undefined,
}));
