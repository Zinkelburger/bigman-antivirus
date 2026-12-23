import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import type { Action } from "./generated/Action";
import type { Event } from "./generated/Event";
import type { NotificationSettings } from "./generated/NotificationSettings";
import type { Preferences } from "./generated/Preferences";
import type { Request } from "./generated/Request";
import type { SourceId } from "./generated/SourceId";
import type { UsageEntry } from "./generated/UsageEntry";
import { call, DisconnectedError, transport } from "./transport";

// While the daemon is unreachable, poll every few seconds so views recover quickly.
const RECONNECT_MS = 3_000;
const poll = (ms: number) => (query: { state: { error: unknown } }) =>
  query.state.error instanceof DisconnectedError ? RECONNECT_MS : ms;

export function useHealth() {
  return useQuery({
    queryKey: ["health"],
    queryFn: () => call({ type: "health" }, "health"),
    refetchInterval: (query) => poll(5_000)(query),
  });
}

export function useStatus() {
  return useQuery({
    queryKey: ["status"],
    queryFn: () => call({ type: "status" }, "status"),
    refetchInterval: (query) => poll(30_000)(query),
  });
}

/** Recent reports, newest first (history summaries; full evidence comes by id). */
export function useHistory(limit = 200) {
  return useQuery({
    queryKey: ["history", limit],
    queryFn: () => call({ type: "history", limit }, "history"),
    refetchInterval: (query) => poll(15_000)(query),
  });
}

/** One report with its full evidence. */
export function useReport(id: string | null) {
  return useQuery({
    queryKey: ["report", id],
    queryFn: () => call({ type: "report", id: id ?? "" }, "report"),
    enabled: id !== null,
    staleTime: Infinity,
  });
}

export function useScanItems(report: string | null) {
  return useQuery({
    queryKey: ["scan-items", report],
    queryFn: () => call({ type: "scan_items", report: report ?? "" }, "scan_items"),
    enabled: report !== null,
  });
}

/** The rows a Running system report listed, with what you said you recognise. */
export function useRunningItems(report: string | null) {
  return useQuery({
    queryKey: ["running-items", report],
    queryFn: () => call({ type: "running_items", report: report ?? "" }, "running_items"),
    enabled: report !== null,
    // A re-check makes a new report; its rows replace the old ones without a gap.
    placeholderData: (previous) => previous,
  });
}

/** Your programs, for choosing one to stop and watch. Read fresh each time the list opens. */
export function usePrograms() {
  return useQuery({
    queryKey: ["programs"],
    queryFn: () => call({ type: "programs" }, "programs"),
    staleTime: 0,
  });
}

/** Stop and watch: watches running now (polled each second while any run) and stopped programs that can be started again. */
export function useStops() {
  return useQuery({
    queryKey: ["stops"],
    queryFn: () => call({ type: "stops" }, "stops"),
    refetchInterval: (query) => (query.state.data?.watching.length ? 1000 : 30_000),
  });
}

/** The skills and plugins an inventory report listed, with their files. */
export function useSkillItems(report: string | null) {
  return useQuery({
    queryKey: ["skill-items", report],
    queryFn: () => call({ type: "skill_items", report: report ?? "" }, "skill_items"),
    enabled: report !== null,
  });
}

export function useQuarantined() {
  return useQuery({ queryKey: ["quarantined"], queryFn: () => call({ type: "quarantined" }, "quarantined") });
}

/** One decoy's access log, newest first; refreshed often while its panel is open. */
export function useCanaryLog(id: string) {
  return useQuery({
    queryKey: ["canary-log", id],
    queryFn: () => call({ type: "canary_log", id }, "canary_log"),
    refetchInterval: (query) => poll(5_000)(query),
  });
}

export function useCanaries() {
  return useQuery({
    queryKey: ["canaries"],
    queryFn: () => call({ type: "canaries" }, "canaries"),
    refetchInterval: (query) => poll(10_000)(query),
  });
}

/**
 * Settings that could harden this computer. The daemon reads them fresh each
 * time (about two seconds), so they refresh on focus and after any change only.
 */
export function useHardening() {
  return useQuery({
    queryKey: ["hardening"],
    queryFn: () => call({ type: "hardening" }, "hardening"),
    staleTime: 60_000,
    refetchInterval: (query) => poll(10 * 60_000)(query),
  });
}

/** The rule registry; it only changes with Bigman itself. */
export function useRules() {
  return useQuery({ queryKey: ["rules"], queryFn: () => call({ type: "rules" }, "rules"), staleTime: Infinity });
}

export function useToolGroups() {
  return useQuery({ queryKey: ["tool-groups"], queryFn: () => call({ type: "tool_groups" }, "tool_groups") });
}

/** Everything a check or an action can change on screen. */
function useRefreshAll() {
  const client = useQueryClient();
  return () => client.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "report" });
}

type CheckRequest = Extract<
  Request,
  { type: "doctor" | "secrets" | "scan" | "update_signatures" | "pdf" | "inspect" | "inspect_any" | "packages" | "lockfile" | "repo_check" | "package_sources" | "changes" | "skills" | "running" | "audit" | "yara" | "canary_test" | "advisories" }
>;

/**
 * Runs a check in the daemon and returns its report. `cancel()` stops it; the
 * cancelled report still arrives and says what was not finished.
 */
export function useCheck() {
  const refresh = useRefreshAll();
  const token = useRef<string | null>(null);
  const mutation = useMutation({
    mutationFn: (request: CheckRequest) => {
      token.current = crypto.randomUUID();
      return call(request, "report", token.current);
    },
    onSettled: () => {
      token.current = null;
      void refresh();
    },
  });
  return {
    ...mutation,
    cancel: () => {
      if (token.current) void transport().cancel(token.current);
    },
  };
}

/** What an action would change, fetched while its dialog is open and never cached. */
export function usePreview(action: Action, enabled: boolean) {
  return useQuery({
    queryKey: ["preview", action],
    queryFn: () => call({ type: "preview", action }, "plan"),
    enabled,
    gcTime: 0,
    staleTime: 0,
    retry: false,
  });
}

/** Apply state changes; every view refreshes afterwards. */
export function useAction() {
  const refresh = useRefreshAll();
  return {
    /** What an action would change now, fetched once (an Undo's own preview). */
    preview: (action: Action) => call({ type: "preview", action }, "plan"),
    /**
     * `fingerprint` is the preview's, for a change made as root: the daemon
     * refuses one that no longer matches what is about to run.
     */
    apply: async (action: Action, fingerprint?: string) => {
      try {
        return await call(fingerprint === undefined ? { type: "apply", action } : { type: "apply", action, fingerprint }, "done");
      } finally {
        void refresh();
      }
    },
  };
}

/**
 * Timeline entries since `since`, newest first. Live pushes prepend to every
 * loaded range (see live.ts), so this refetches only as a fallback.
 */
export function useEvents(since: number, sources: SourceId[] = [], limit = 20_000) {
  return useQuery({
    queryKey: ["events", since, sources, limit],
    queryFn: () => call({ type: "events", since, until: null, sources, limit }, "events"),
    refetchInterval: (query) => poll(60_000)(query),
  });
}

/** One install receipt; it changes once, when its after-effects are attached. */
export function useReceipt(id: string) {
  return useQuery({ queryKey: ["receipt", id], queryFn: () => call({ type: "receipt", id }, "receipt"), staleTime: 60_000 });
}

/**
 * Every open item: a distinct thing rated Review or High that nobody has dealt
 * with yet, with its newest entry. The rail badge, Overview and Protect's
 * sub-tab counts all read this one list; a push reloads it whenever an item
 * opens or closes.
 */
export function useOpenItems() {
  return useQuery({
    queryKey: ["open-items"],
    queryFn: () => call({ type: "open_items" }, "open_items"),
    refetchInterval: (query) => poll(60_000)(query),
  });
}

/**
 * Bigman's own readiness in one answer: tools, signatures, the background
 * service, the startup baseline, each source and sink, and when each check it
 * runs on its own last ran. Setup's checklist, Overview and the status strip
 * read this and nothing else.
 */
export function useReadiness() {
  return useQuery({
    queryKey: ["readiness"],
    queryFn: () => call({ type: "readiness" }, "readiness"),
    refetchInterval: (query) => poll(15_000)(query),
  });
}

/** Past decisions, newest first, each with the way to take it back while it holds. */
export function useDecisions(limit = 200) {
  return useQuery({
    queryKey: ["decisions", limit],
    queryFn: () => call({ type: "decisions", limit }, "decisions"),
    refetchInterval: (query) => poll(30_000)(query),
  });
}

/** Mark as reviewed, or its undo: for entries with no verb of their own. */
export function useReviewed() {
  const client = useQueryClient();
  return useMutation({
    // Closing covers entries up to the one shown, so one that arrived meanwhile stays open.
    mutationFn: ({ event, reviewed }: { event: Pick<Event, "source" | "key" | "id">; reviewed: boolean }) =>
      call(
        reviewed
          ? { type: "close_item", source: event.source, key: event.key, through: event.id }
          : { type: "reopen_item", source: event.source, key: event.key },
        "attention",
      ),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["open-items"] });
      void client.invalidateQueries({ queryKey: ["decisions"] });
    },
  });
}

/**
 * Stored throughput over the last `seconds`, about `points` buckets per interface,
 * read up to the moment of each fetch so nothing the daemon recorded is missing.
 */
export function useSamples(seconds: number, points: number, refetchMs: number) {
  return useQuery({
    queryKey: ["samples", seconds, points],
    queryFn: () => {
      const until = Math.floor(Date.now() / 1000);
      return call({ type: "samples", since: until - seconds, until, points }, "samples");
    },
    refetchInterval: (query) => poll(refetchMs)(query),
    placeholderData: (previous) => previous,
  });
}

/** TCP traffic by program over the last `seconds`, in about `points` intervals. */
export function useTraffic(seconds: number, points: number, refetchMs: number) {
  return useQuery({
    queryKey: ["traffic", seconds, points],
    queryFn: () => {
      const until = Math.floor(Date.now() / 1000);
      return call({ type: "traffic", since: until - seconds, until, points }, "traffic");
    },
    refetchInterval: (query) => poll(refetchMs)(query),
    placeholderData: (previous) => previous,
  });
}

/** Connections and listeners right now. */
export function useNetwork() {
  return useQuery({
    queryKey: ["network"],
    queryFn: () => call({ type: "network" }, "network"),
    refetchInterval: (query) => poll(3_000)(query),
  });
}

/** Each live source's health. */
export function useSources() {
  return useQuery({
    queryKey: ["sources"],
    queryFn: () => call({ type: "sources" }, "sources"),
    refetchInterval: (query) => poll(10_000)(query),
  });
}

export function usePreferences() {
  return useQuery({ queryKey: ["preferences"], queryFn: () => call({ type: "preferences" }, "preferences") });
}

export function useSetPreferences() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (preferences: Preferences) => call({ type: "set_preferences", preferences }, "preferences"),
    onSuccess: (preferences) => {
      client.setQueryData(["preferences"], preferences);
      // A source turned off or on shows as such in What is collected.
      void client.invalidateQueries({ queryKey: ["sources"] });
    },
  });
}

export function useNotifications() {
  return useQuery({ queryKey: ["notifications"], queryFn: () => call({ type: "notifications" }, "notifications") });
}

export function useSetNotifications() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (settings: NotificationSettings) => call({ type: "set_notifications", settings }, "notifications"),
    onSuccess: (settings) => client.setQueryData(["notifications"], settings),
  });
}

/** Whether the usage log is kept, and the file it is in. */
export function useUsageLog() {
  return useQuery({ queryKey: ["usage-log"], queryFn: () => call({ type: "usage_log" }, "usage_log") });
}

export function useSetUsageLog() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (on: boolean) => call({ type: "set_usage_log", on }, "usage_log"),
    onSuccess: (log) => client.setQueryData(["usage-log"], log),
  });
}

/** Adds to the usage log; bigmand ignores it while the log is off. */
export const addUsage = (entries: UsageEntry[]) => call({ type: "add_usage", entries }, "usage_log");

/** What Bigman sends to a log collector, and how each sink is doing. Changes go through `Action` "export". */
export function useExport() {
  return useQuery({
    queryKey: ["export"],
    queryFn: () => call({ type: "export" }, "export"),
    refetchInterval: (query) => poll(10_000)(query),
  });
}

/**
 * The administrator's policy as bigmand applies it. Polled, since an
 * administrator can change the file at any time; when what it locks changes,
 * the settings it locks are read again so every switch shows its real state.
 */
export function usePolicy() {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["policy"],
    queryFn: () => call({ type: "policy" }, "policy"),
    refetchInterval: (q) => poll(10_000)(q),
  });
  const seen = useRef<string | null>(null);
  const key = query.data ? JSON.stringify([query.data.sha256, query.data.error, query.data.locks]) : null;
  useEffect(() => {
    if (key === null) return;
    if (seen.current !== null && seen.current !== key) {
      void client.invalidateQueries({ predicate: (q) => ["preferences", "notifications", "export", "sources"].includes(String(q.queryKey[0])) });
    }
    seen.current = key;
  }, [key, client]);
  return query;
}

/**
 * The settings the policy locks, by dotted name (`checks.watch_downloads`), or
 * null while that is not known yet, so no switch is offered before it is.
 * A daemon that cannot say (an error) locks nothing.
 */
export function useLocked(): ReadonlySet<string> | null {
  const policy = usePolicy();
  if (policy.isPending) return null;
  return new Set(Object.keys(policy.data?.locks ?? {}));
}

/** Answers a previewed package transaction. */
export function decide(id: string, proceed: boolean) {
  return call({ type: "decide", id, proceed }, "done");
}

export function useOpenTool() {
  return useMutation({ mutationFn: (tool: string) => call({ type: "open_tool", tool }, "done") });
}
