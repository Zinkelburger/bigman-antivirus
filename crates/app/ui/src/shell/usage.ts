import { useEffect } from "react";
import { addUsage, useUsageLog, type UsageEntry, type UsageKind } from "@/ipc";
import { useShell } from "./store";

const SEND_MS = 5_000;
const CONTROLS = "button, summary, a[href], [role=tab], [role=option], [role=row], [role=switch], [role=radio], select";

/** The view in front, as the log names it: "overview", "protect/running". */
function viewName(): string {
  const { tab, protectView, setupView, activityView } = useShell.getState();
  if (tab === "protect") return `protect/${protectView ?? "first"}`;
  if (tab === "setup") return `setup/${setupView}`;
  if (tab === "activity") return `activity/${activityView}`;
  return tab;
}

/**
 * What a pressed control is called in the log: Bigman's own words for it. A
 * list row, or a button holding one, is about something on the computer, so it
 * is logged as a row of its list and nothing more. Figures become "#".
 */
export function controlName(target: EventTarget | null): string | null {
  const el = target instanceof Element ? target.closest<HTMLElement>(CONTROLS) : null;
  if (!el) return null;
  const list = el.closest("[role=listbox], [role=grid], table, [data-usage-list]");
  if (list) return `row in ${(list.getAttribute("data-usage-list") ?? list.getAttribute("aria-label") ?? "a list").replace(/\d+/g, "#")}`;
  const labelled = el.getAttribute("data-usage") ?? el.getAttribute("aria-label") ?? (el.id ? document.querySelector(`label[for="${CSS.escape(el.id)}"]`)?.textContent : null);
  const text = (labelled ?? el.textContent).replace(/\s+/g, " ").trim().replace(/\d+/g, "#");
  const role = el.getAttribute("role") ?? el.tagName.toLowerCase();
  return text === "" || text.length > 60 ? role : text;
}

/**
 * Keeps the usage log while it is on (Setup, Settings): views shown, controls
 * pressed, and when the window came and went. bigmand writes it to a file on
 * this computer; nothing is collected while it is off.
 */
export function useUsage(): void {
  const on = useUsageLog().data?.on ?? false;
  useEffect(() => {
    if (!on) return;
    let waiting: UsageEntry[] = [];
    let view = "";
    const note = (kind: UsageKind, name: string) => waiting.push({ at: Math.floor(Date.now() / 1000), by: "you", kind, name });
    const send = () => {
      if (waiting.length === 0) return;
      const entries = waiting;
      waiting = [];
      // The log is a convenience: entries that cannot be sent are dropped.
      addUsage(entries).catch(() => undefined);
    };
    const show = () => {
      if (viewName() === view) return;
      view = viewName();
      note("view", view);
    };
    const onClick = (event: MouseEvent) => {
      const name = controlName(event.target);
      if (name) note("press", name);
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") {
        note("close", "window");
        send();
      } else {
        note("open", "window");
        view = "";
        show();
      }
    };
    // Started at login, Bigman waits in the tray: nobody is looking until it shows.
    if (document.visibilityState !== "hidden") {
      note("open", "window");
      show();
    }
    const stopWatching = useShell.subscribe(show);
    const timer = setInterval(send, SEND_MS);
    document.addEventListener("click", onClick, true);
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", send);
    return () => {
      stopWatching();
      clearInterval(timer);
      document.removeEventListener("click", onClick, true);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", send);
      send();
    };
  }, [on]);
}
