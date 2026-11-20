// Activity > Decisions: every closing and reopening Bigman recorded, newest
// first, who made it, what it covered, and Take back while it still holds.
// The same record goes to an organization's log collector when sending is on.
import { useMemo, useState } from "react";
import {
  ActionButton,
  ActionDialog,
  EmptyState,
  formatDate,
  formatTime,
  IncompleteNotice,
  plural,
  SeverityBadge,
  Skeleton,
  sourceLabel,
  useToasts,
  VERB_LABEL,
  FilterChips,
} from "@/design";
import { useDecisions, useReviewed, type PastDecision } from "@/ipc";

const WHO = [
  { value: "you", label: "Yours" },
  { value: "bigmand", label: "Bigman's" },
] as const;

/** Takes back Mark as reviewed on every item the decision covered. */
function Reopen({ decision }: { decision: PastDecision }) {
  const reviewed = useReviewed();
  const toast = useToasts((s) => s.push);
  const takeBack = () => {
    for (const item of decision.items) {
      reviewed.mutate(
        { event: { source: item.source, key: item.key, id: 0 }, reviewed: false },
        {
          onSuccess: () => {
            toast("Taken back. It counts as an entry to review again.");
            // The button is gone with the decision it undid; focus stays in the list it was in.
            requestAnimationFrame(() => document.getElementById("decisions-list")?.focus());
          },
        },
      );
    }
  };
  return (
    <ActionButton busy={reviewed.isPending} onClick={takeBack}>
      Take back
    </ActionButton>
  );
}

function Row({ decision: d }: { decision: PastDecision }) {
  const mine = d.by !== "bigmand";
  const [first] = d.items;
  const what = first?.summary ?? d.subject;
  const more = d.items.length > 1 ? ` and ${plural(d.items.length - 1, "other entry")}` : "";
  return (
    <li className="grid grid-cols-[7.5rem_minmax(0,1fr)_auto] items-start gap-x-4 border-b border-rule px-4 py-3 last:border-b-0">
      <span className="flex flex-col text-small text-ink-muted">
        <span>{formatDate(d.at)}</span>
        <span>{formatTime(d.at)}</span>
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="font-semibold text-ink">{VERB_LABEL[d.verb]}</span>
        <span className="line-clamp-2 text-small text-ink">
          {what}
          {more}
        </span>
        <span className="flex flex-wrap items-center gap-2 text-small text-ink-muted">
          {mine ? `By you (${d.by})` : "By Bigman: what it was about no longer applies"}
          {first && <> · {sourceLabel(first.source)}</>}
          {first?.severity && first.severity !== "info" && <SeverityBadge severity={first.severity} />}
        </span>
      </span>
      <span className="flex items-center gap-2">
        {d.undo && (
          <ActionDialog
            action={d.undo}
            label={d.undo.kind === "undo_hardening" ? "Undo…" : "Take back…"}
          />
        )}
        {d.reopenable && <Reopen decision={d} />}
      </span>
    </li>
  );
}

export function DecisionsView() {
  const decisions = useDecisions();
  const [who, setWho] = useState<Set<string>>(new Set());
  const shown = useMemo(
    () => (decisions.data ?? []).filter((d) => who.size === 0 || who.has(d.by === "bigmand" ? "bigmand" : "you")),
    [decisions.data, who],
  );
  if (decisions.isPending) return <Skeleton shape="rows" count={6} />;
  if (decisions.isError) return <IncompleteNotice title="Decisions could not be listed" errors={[decisions.error.message]} />;
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 max-w-[56ch] text-ink-muted">
        Every entry to review that was dealt with, newest first: what was decided, by whom, and when. Take back undoes a decision while it is
        still the last word on its entries; the entry then counts again. Undo reverses a change Bigman made to this computer.
      </p>
      {decisions.data.length === 0 ? (
        <EmptyState>
          When you say you recognise something, leave a suggestion as it is or mark an entry as reviewed, it is listed here with the way to take it
          back.
        </EmptyState>
      ) : (
        <>
          <FilterChips
            label="Show decisions by"
            options={WHO.map((o) => ({ ...o, count: decisions.data.filter((d) => (d.by === "bigmand") === (o.value === "bigmand")).length }))}
            selected={who}
            onChange={setWho}
          />
          <ul id="decisions-list" tabIndex={-1} aria-label="Decisions" className="m-0 flex list-none flex-col rounded-panel border border-rule bg-surface p-0">
            {shown.map((d) => (
              <Row key={d.id} decision={d} />
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
