import { ActionButton, CheckStatus, LastResult, useNavigate } from "@/design";
import { useCheck, useHistory, useToolGroups } from "@/ipc";

/** Optional upstream tools; their output is kept verbatim as evidence. */
export function AuditsView() {
  const audit = useCheck();
  const groups = useToolGroups();
  const last = useHistory().data?.find((r) => r.kind === "lynis integration" || r.kind === "osquery integration");
  const lynis = groups.data?.find((g) => g.id === "lynis")?.installed ?? false;
  const osquery = groups.data?.find((g) => g.id === "osquery")?.installed ?? true;
  const openSetup = useNavigate((n) => n.openSetup);
  const run = (tool: string) => audit.mutate({ type: "audit", tool, path: "/" });
  return (
    <div className="flex flex-col gap-5">
      {!audit.data && !audit.isPending && <LastResult report={last} empty="No audits have run yet." />}
      <section aria-label="System audits" className="flex flex-col gap-3">
        <p className="m-0 max-w-[56ch] text-ink-muted">
          These run installed tools as you, so checks that need administrator access are reported as not run. Their output is kept
          as it is, as evidence. For settings Bigman can change for you, see Hardening.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <ActionButton disabled={audit.isPending || !lynis} onClick={() => run("lynis")}>
            Lynis audit
          </ActionButton>
          <ActionButton disabled={audit.isPending} onClick={() => run("osquery")}>
            osquery process list
          </ActionButton>
          {(!lynis || !osquery) && (
            <>
              <span className="text-small text-ink-muted">{!lynis ? "Lynis is not installed." : "osquery is not installed."}</span>
              <ActionButton variant="quiet" onClick={() => openSetup()}>
                Install it in Setup
              </ActionButton>
            </>
          )}
        </div>
      </section>
      <CheckStatus check={audit} running="Running the audit" />
    </div>
  );
}
