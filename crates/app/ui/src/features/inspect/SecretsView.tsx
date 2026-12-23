import { ActionButton, CheckStatus, LastResult } from "@/design";
import { useCheck, useHistory } from "@/ipc";

/** Where secrets lie in readable files; the report never holds a value. */
export function SecretsView() {
  const check = useCheck();
  const last = useHistory().data?.find((r) => r.kind === "Passwords and tokens in plain files");
  return (
    <div className="flex flex-col gap-5">
      {!check.data && !check.isPending && <LastResult report={last} empty="Not looked for yet." />}
      <section aria-label="Passwords and tokens" className="flex flex-col gap-3">
        <p className="m-0 max-w-[56ch] text-ink-muted">
          Malicious packages copy the files where git, npm, cloud tools and your shell keep passwords and tokens. This says which
          of yours have one, on which line, and where to keep it instead. It never shows or sends the value.
        </p>
        <div>
          <ActionButton disabled={check.isPending} onClick={() => check.mutate({ type: "secrets" })}>
            Look for them
          </ActionButton>
        </div>
      </section>
      <CheckStatus check={check} running="Looking for passwords and tokens" />
    </div>
  );
}
