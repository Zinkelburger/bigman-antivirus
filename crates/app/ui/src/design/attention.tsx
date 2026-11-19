// What needs your attention: open items (a thing rated Review or High that
// nobody has dealt with), which Protect sub-view decides each one, and what an
// entry's panel offers to close it. The rail badge, Overview's result line and
// list, Activity's "To review" filter and Protect's sub-tab counts all read
// the daemon's one list of open items, so they say the same number. (Activity
// can only mark the rows it loaded: its newest 20,000 entries.)
import { useOpenItems, useReviewed, type Event, type OpenItem, type Verb } from "@/ipc";
import { ActionButton } from "./components/ActionButton";
import { useToasts } from "./components/Toast";

/** The Protect sub-views that hold decisions. */
export type DecisionPlace = "hardening" | "files" | "updates" | "startup" | "running" | "skills" | "canaries" | "audits";

export const PLACE_LABEL: Record<DecisionPlace, string> = {
  hardening: "Hardening",
  files: "Files",
  updates: "Updates",
  startup: "Startup files",
  running: "Running",
  skills: "AI skills",
  canaries: "Canaries",
  audits: "Audits",
};

/** The Protect sub-view an open item belongs to, if any. */
export function placeOf(item: OpenItem): DecisionPlace | null {
  const { source } = item.event;
  if (source === "hardening") return "hardening";
  if (source === "running" || item.report_kind === "Stop and watch") return "running";
  if (source === "skill") return "skills";
  if (source === "canary") return "canaries";
  switch (item.report_kind) {
    case "File scan":
      return "files";
    case "Security updates":
    case "Package sources":
      return "updates";
    case "Persistence changes":
      return "startup";
    default:
      return item.report_kind?.endsWith(" integration") ? "audits" : null;
  }
}

/** How many open items each Protect sub-view holds. */
export function countByPlace(items: readonly OpenItem[]): Partial<Record<DecisionPlace, number>> {
  const counts: Partial<Record<DecisionPlace, number>> = {};
  for (const item of items) {
    const place = placeOf(item);
    if (place) counts[place] = (counts[place] ?? 0) + 1;
  }
  return counts;
}

/** The row, skill or suggestion an item is about, as its Protect view names it. */
export function detailKey(item: OpenItem): string {
  const { key } = item.event;
  const inner = (prefix: string) => {
    const rest = key.startsWith(prefix) ? key.slice(prefix.length) : key;
    const cut = rest.lastIndexOf(":");
    return cut > 0 ? rest.slice(0, cut) : rest;
  };
  switch (item.event.source) {
    case "running":
      return inner("running:");
    case "skill":
      return inner("skill:");
    case "hardening":
      return key.replace(/^harden:/, "");
    default:
      return key;
  }
}

/** Whether two entries belong to the same item: the same source and key. */
export const sameItem = (a: Pick<Event, "source" | "key">, b: Pick<Event, "source" | "key">) => a.source === b.source && a.key === b.key;

/** The open item an entry belongs to, while it is open. */
export function useOpenItemFor(event: Event): OpenItem | undefined {
  return useOpenItems().data?.find((i) => sameItem(i.event, event));
}

/** Opens the Protect sub-view where an item is decided, at the thing itself. */
export type OnDecide = (place: DecisionPlace, key: string) => void;

const Hint = ({ children }: { children: React.ReactNode }) => (
  <p className="m-0 max-w-[56ch] text-small text-ink-muted">{children}</p>
);

/** Mark as reviewed, with Undo in its toast. Only for entries with no verb of their own. */
export function MarkReviewed({ event }: { event: Event }) {
  const reviewed = useReviewed();
  const toast = useToasts((s) => s.push);
  const mark = () =>
    reviewed.mutate(
      { event, reviewed: true },
      { onSuccess: () => toast("Marked as reviewed.", { label: "Take back", run: () => reviewed.mutate({ event, reviewed: false }) }) },
    );
  return (
    <section aria-label="To review" className="flex flex-col gap-2">
      <Hint>
        Marking it as reviewed records that you read it. It does not change its rating, and it counts again if Bigman sees
        it again. Protect › Decisions can take it back.
      </Hint>
      <div>
        <ActionButton busy={reviewed.isPending} onClick={mark}>
          Mark as reviewed
        </ActionButton>
      </div>
      {reviewed.isError && <p className="m-0 max-w-[56ch] text-small text-ink">{reviewed.error.message}</p>}
    </section>
  );
}

const VERB_HINT: Partial<Record<OpenItem["decide"], string>> = {
  mark_known: "Mark as known, in Protect › Running, closes this entry.",
  approve: "Mark as known, in Protect › AI skills, closes this entry.",
  leave_as_is: "Making the change or Leave as it is, in Protect › Hardening, closes this entry.",
  quarantine: "This entry closes once every file the scan flagged is in quarantine.",
  accept_baseline: "Mark as known, below, closes this entry.",
};

/**
 * What each recorded decision was, in the words the views use. Three verbs say
 * "I have dealt with this" and promise different things: Mark as known (this
 * thing as it is now; it counts again if it changes), Leave as it is (do not
 * suggest this change), Mark as reviewed (I read it; it counts again if seen
 * again). Every one of them is taken back with Take back. Undo and Restore are
 * kept for changes to the computer.
 */
export const VERB_LABEL: Record<Verb, string> = {
  mark_known: "Marked as known",
  approve: "Marked as known",
  accept_baseline: "Marked the startup files as known",
  leave_as_is: "Left as it is",
  harden: "Made the suggested change",
  quarantine: "Quarantined every flagged file",
  looked: "Marked as reviewed",
  no_longer_applies: "No longer applies",
  seen: "Marked as seen, before this version",
  carried_over: "Decided before this version",
  take_back_mark: "Took back the mark",
  take_back_approval: "Took back the mark",
  restore_baseline: "Took back the mark on the startup files",
  suggest_again: "Took back Leave as it is",
  undo_hardening: "Undid the change",
  restore: "Restored a quarantined file",
  reopen: "Took back Mark as reviewed",
};

/** What closes an open entry, shown at the top of its panel. */
export function DecisionFor({ item, onDecide }: { item: OpenItem; onDecide?: OnDecide | undefined }) {
  if (item.decide === "looked") return <MarkReviewed event={item.event} />;
  const place = placeOf(item);
  const goes = (item.decide === "mark_known" || item.decide === "approve" || item.decide === "leave_as_is" || item.decide === "quarantine") && place && onDecide;
  return (
    <section aria-label="To review" className="flex flex-col gap-2">
      <Hint>{VERB_HINT[item.decide]}</Hint>
      {goes && (
        <div>
          <ActionButton onClick={() => onDecide(place, detailKey(item))}>Open in {PLACE_LABEL[place]}</ActionButton>
        </div>
      )}
    </section>
  );
}
