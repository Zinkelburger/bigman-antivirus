import { useEffect } from "react";
import { useShell, type ProtectView } from "@/shell/store";

export type { ProtectView };

/**
 * The open sub-view, kept in the shell store so other tabs can open one. Until
 * one is chosen it is `fallback`: the first view with entries to review.
 */
export function useProtectView(fallback: ProtectView) {
  const view = useShell((s) => s.protectView) ?? fallback;
  const setView = useShell((s) => s.setProtectView);
  return { view, setView };
}

/**
 * Opens the drill-down another tab asked for (an entry to review lands on the
 * row, skill or suggestion where it is decided), once the view can show it.
 */
export function useRequestedDetail(view: ProtectView, ready: boolean, show: (key: string) => void) {
  const detail = useShell((s) => s.protectDetail);
  const take = useShell((s) => s.takeProtectDetail);
  useEffect(() => {
    if (!ready || detail?.view !== view) return;
    take();
    show(detail.key);
  }, [ready, detail, view, take, show]);
}
