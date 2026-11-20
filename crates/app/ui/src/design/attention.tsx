// What needs your attention: open items (a thing rated Review or High that
// nobody has dealt with), which Protect sub-view decides each one, and what an
// entry's panel offers to close it. The rail badge, Overview's result line and
// list, Activity's "To review" filter and Protect's sub-tab counts all read
// the daemon's one list of open items, so they say the same number. (Activity
// can only mark the rows it loaded: its newest 20,000 entries.)
import { useRef, useState, type ReactNode, type Ref } from "react";
import { useDecisions, useOpenItems, useReviewed, type Event, type OpenItem, type Verb } from "@/ipc";
import { ActionDialog } from "./action";
import { ActionButton } from "./components/ActionButton";
import { formatDate } from "./format";

/** The Protect sub-views that hold decisions. */
export type DecisionPlace = "hardening" | "files" | "updates" | "startup" | "running" | "skills" | "canaries";

export const PLACE_LABEL: Record<DecisionPlace, string> = {
  hardening: "Hardening",
  files: "Files",
  updates: "Updates",
  startup: "Startup files",
  running: "Running",
  skills: "AI skills",
  canaries: "Canaries",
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
      // An audit by another tool, an inspection, a receipt: decided in its own panel.
      return null;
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

/** What an entry to review says in a list: what was found, never just which check ran. */
export const itemSentence = (item: OpenItem) => item.headline ?? item.event.summary;

/**
 * The line under it, when the sentence is the finding: which check found it
 * and where (the entry's own sentence, without its count), and how many more
 * findings that check holds.
 */
export function itemContext(item: OpenItem): string | undefined {
  if (item.headline === null) return undefined;
  if (item.event.source === "hardening") return "A setting Bigman suggests changing";
  const [check] = item.event.summary.split(" · ");
  return item.more > 0 ? `${check ?? ""} · ${item.more === 1 ? "1 more finding" : `${String(item.more)} more findings`}` : check;
}

/** Whether two entries belong to the same item: the same source and key. */
export const sameItem = (a: Pick<Event, "source" | "key">, b: Pick<Event, "source" | "key">) => a.source === b.source && a.key === b.key;

/** The open item an entry belongs to, while it is open. */
export function useOpenItemFor(event: Event): OpenItem | undefined {
  return useOpenItems().data?.find((i) => sameItem(i.event, event));
}

/** Opens the Protect sub-view where an item is decided, at the thing itself. */
export type OnDecide = (place: DecisionPlace, key: string) => void;

/**
 * The panels the Protect views offer for one of their own things (a running
 * row, a skill, a suggestion), by place. A view provides its panel when it
 * loads; Overview, Activity and Network then open an entry to the same panel,
 * decision included, without leaving the list it was opened from.
 */
const provided = new Map<DecisionPlace, (key: string) => ReactNode>();

export function provideDecision(place: DecisionPlace, render: (key: string) => ReactNode) {
  provided.set(place, render);
}

/** The verbs whose decision is made on the thing itself, in its Protect view. */
const ON_THE_THING = new Set<OpenItem["decide"]>(["mark_known", "approve", "leave_as_is"]);

/** The thing an open item is decided on, when its Protect view has provided a panel for it. */
export interface DecisionOwner {
  place: DecisionPlace;
  key: string;
}

export function decisionOwner(item: OpenItem): DecisionOwner | null {
  const place = placeOf(item);
  if (!place || !ON_THE_THING.has(item.decide) || !provided.has(place)) return null;
  return { place, key: detailKey(item) };
}

/** The Protect view's own panel for that thing: what was found, its evidence and its decision. */
export function decisionPanel(owner: DecisionOwner): ReactNode {
  return provided.get(owner.place)?.(owner.key) ?? null;
}

/**
 * Where a panel's decision sits: one bar at the foot of the panel, always in
 * view, after what was found and its evidence. Every panel that closes an
 * entry uses it, so the decision is in the same place whatever was opened.
 */
export function PanelFooter({ children, ref }: { children: ReactNode; ref?: Ref<HTMLDivElement> | undefined }) {
  return (
    <div ref={ref} className="sticky -bottom-4 -mx-4 -mb-4 mt-auto flex flex-wrap items-center gap-x-3 gap-y-2 border-t border-rule bg-surface px-4 py-3">
      {children}
    </div>
  );
}

const Hint = ({ children }: { children: ReactNode }) => (
  <p className="m-0 max-w-[56ch] basis-full text-pretty text-small text-ink-muted">{children}</p>
);

/**
 * Mark as reviewed, for entries with no verb of their own. Once marked, the
 * same bar says so and offers Take back, so the panel never shows a decision
 * that was already made.
 */
export function MarkReviewed({ event }: { event: Event }) {
  const reviewed = useReviewed();
  const [marked, setMarked] = useState(false);
  const bar = useRef<HTMLDivElement>(null);
  // The button that had focus is replaced by the one that undoes it.
  const refocus = () => requestAnimationFrame(() => bar.current?.querySelector("button")?.focus());
  const set = (to: boolean) =>
    reviewed.mutate(
      { event, reviewed: to },
      {
        onSuccess: () => {
          setMarked(to);
          refocus();
        },
      },
    );
  return (
    <PanelFooter ref={bar}>
      {marked ? (
        <>
          <p role="status" className="m-0 text-ink">
            Marked as reviewed. It no longer counts.
          </p>
          <ActionButton variant="quiet" busy={reviewed.isPending} onClick={() => set(false)}>
            Take back
          </ActionButton>
        </>
      ) : (
        <>
          <ActionButton busy={reviewed.isPending} onClick={() => set(true)}>
            Mark as reviewed
          </ActionButton>
          <Hint>
            Records that you read it. Its rating stays, and it counts again if Bigman sees it again. Activity lists what you decided and can take it
            back.
          </Hint>
        </>
      )}
      {reviewed.isError && <p className="m-0 max-w-[56ch] basis-full text-small text-ink">{reviewed.error.message}</p>}
    </PanelFooter>
  );
}

/**
 * The bar of an entry rated Review or High that no longer waits: what was
 * decided, when and by whom, with the way to take it back while that decision
 * still holds. Without it a decided entry would open with no sign of its
 * decision, and Take back would exist only in Activity's list.
 */
export function ClosedBar({ source, itemKey }: { source: Event["source"]; itemKey: string }) {
  const decisions = useDecisions().data;
  const reviewed = useReviewed();
  // Newest first: the last word on this item.
  const last = decisions?.find((d) => d.items.some((i) => i.source === source && i.key === itemKey));
  if (!decisions) return null;
  const mine = last && !last.reopen ? last : undefined;
  return (
    <PanelFooter>
      <p role="status" className="m-0 text-ink">
        {mine
          ? `${VERB_LABEL[mine.verb]} on ${formatDate(mine.at)}${mine.by === "bigmand" ? ", by Bigman: what it was about no longer applies" : ""}. It no longer counts.`
          : "This entry no longer waits for review."}
      </p>
      {mine?.reopenable && (
        <ActionButton variant="quiet" busy={reviewed.isPending} onClick={() => reviewed.mutate({ event: { source, key: itemKey, id: 0 }, reviewed: false })}>
          Take back
        </ActionButton>
      )}
      {mine?.undo && <ActionDialog action={mine.undo} label={mine.undo.kind === "undo_hardening" ? "Undo…" : "Take back…"} variant="quiet" />}
    </PanelFooter>
  );
}

/**
 * Mark as reviewed for a thing listed outside the timeline (a listening
 * program on Network): shown while its item is open, and kept after it was
 * closed here so the bar can say so and offer Take back. A rated thing whose
 * entry was decided earlier shows that decision instead.
 */
export function ReviewBar({ source, itemKey, rated }: { source: Event["source"]; itemKey: string; rated: boolean }) {
  const item = useOpenItems().data?.find((i) => i.event.source === source && i.event.key === itemKey);
  const [event, setEvent] = useState<Event | null>(null);
  if (item?.decide === "looked" && event === null) setEvent(item.event);
  if (event) return <MarkReviewed event={event} />;
  // Rated, listed, and not waiting: say what was decided, if anything was.
  return rated && !item ? <ClosedBar source={source} itemKey={itemKey} /> : null;
}

const VERB_HINT: Partial<Record<OpenItem["decide"], string>> = {
  mark_known: "I recognise this, in Protect › Running, closes this entry.",
  approve: "I recognise this, in Protect › AI skills, closes this entry.",
  leave_as_is: "Making the change or Leave as it is, in Protect › Hardening, closes this entry.",
  quarantine: "This entry closes once every file the scan flagged is in quarantine. Quarantine is beside each file, above.",
  accept_baseline: "Records the list above as it is now. It does not say anything in it is trustworthy, and you can take it back.",
};

/**
 * What each recorded decision was, in the words the views use. Three verbs say
 * "I have dealt with this" and promise different things: I recognise this
 * (this thing as it is now; it counts again if it changes), Leave as it is (do
 * not suggest this change), Mark as reviewed (I read it; it counts again if
 * seen again). Every one of them is taken back with Take back. Undo and
 * Restore are kept for changes to the computer.
 */
export const VERB_LABEL: Record<Verb, string> = {
  mark_known: "Recognised",
  approve: "Recognised",
  accept_baseline: "Recognised the startup files",
  leave_as_is: "Left as it is",
  harden: "Made the suggested change",
  quarantine: "Quarantined every flagged file",
  looked: "Marked as reviewed",
  no_longer_applies: "No longer applies",
  seen: "Marked as seen, before this version",
  carried_over: "Decided before this version",
  take_back_mark: "Took back Recognised",
  take_back_approval: "Took back Recognised",
  restore_baseline: "Took back Recognised on the startup files",
  suggest_again: "Took back Leave as it is",
  undo_hardening: "Undid the change",
  restore: "Restored a quarantined file",
  reopen: "Took back Mark as reviewed",
};

/**
 * What closes an open entry, at the foot of its panel. Used when the panel
 * shows the entry's report or what was seen; a Protect view's own panel
 * (`decisionPanel`) carries its decision itself.
 */
export function DecisionFor({ item, onDecide }: { item: OpenItem; onDecide?: OnDecide | undefined }) {
  if (item.decide === "looked") return <MarkReviewed event={item.event} />;
  const place = placeOf(item);
  const goes = ON_THE_THING.has(item.decide) && place && onDecide;
  // The startup list is decided as a whole, on the comparison the entry links to.
  const list = item.decide === "accept_baseline" && item.event.link?.kind === "report" ? item.event.link.id : null;
  return (
    <PanelFooter>
      {goes && <ActionButton onClick={() => onDecide(place, detailKey(item))}>Open in {PLACE_LABEL[place]}</ActionButton>}
      {list && <ActionDialog action={{ kind: "accept_baseline", report: list }} label="I recognise these…" />}
      <Hint>{VERB_HINT[item.decide]}</Hint>
    </PanelFooter>
  );
}
