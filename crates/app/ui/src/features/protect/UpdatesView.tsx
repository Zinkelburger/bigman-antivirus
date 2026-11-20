import { CheckStatus, Disclosure, LastResult, scheduledCheck, ScheduleLine } from "@/design";
import { useCheck, useHistory, useReadiness } from "@/ipc";

const HOW = (
  <>
    Installed packages are compared with your distribution&apos;s own security data (Fedora, Debian or Arch Linux), and
    updates that fix a vulnerability known to be exploited come first. On Fedora, dnf refreshes its repository lists;
    on Debian and Arch, Bigman downloads the public security data, and on every system CISA&apos;s catalog of
    exploited vulnerabilities. No list of your packages is sent anywhere, and Bigman never installs anything.
  </>
);

export function UpdatesView() {
  const check = useCheck();
  const last = useHistory().data?.find((r) => r.kind === "Security updates");
  const run = () => check.mutate({ type: "advisories", refresh: false, offline: false });
  return (
    <div className="flex flex-col gap-5">
      {!check.data && !check.isPending && <LastResult report={last} empty="Bigman has not checked for security updates yet." />}
      <section aria-label="Security updates" className="flex flex-col gap-3">
        {last || check.data ? (
          <div className="max-w-[56ch] text-small text-ink-muted">
            <Disclosure panel={false} summary="How this works">
              <p className="m-0">{HOW}</p>
            </Disclosure>
          </div>
        ) : (
          <p className="m-0 max-w-[56ch] text-ink-muted">{HOW}</p>
        )}
        <ScheduleLine name="updates" ranAt={(check.data ?? last)?.created} busy={check.isPending} onCheck={run} />
      </section>
      <CheckStatus check={check} running="Checking for security updates" detail="Reading installed packages and the distribution's security data." />
      <PackageSources />
    </div>
  );
}

/** Where updates come from: signatures, HTTPS, key scope and overrides of each package source. */
function PackageSources() {
  const check = useCheck();
  const last = useHistory().data?.find((r) => r.kind === "Package sources");
  const read = scheduledCheck(useReadiness().data, "package_sources")?.last ?? null;
  return (
    <section aria-labelledby="package-sources" className="flex flex-col gap-3 border-t border-rule pt-5">
      <h2 id="package-sources" className="m-0 text-body font-semibold text-ink">
        Package sources
      </h2>
      <p className="m-0 max-w-[56ch] text-ink-muted">
        Where updates come from: apt, dnf, zypper and pacman repositories, Flatpak remotes and Nix caches. Bigman
        reads their configuration for skipped signature checks, plain HTTP, keys trusted too widely and third-party
        sources that outrank your distribution. No repository is contacted.
      </p>
      {/* "Not read yet" only while the schedule has not read them either; its line below says when it did. */}
      {!check.data && !check.isPending && (last ?? !read) && <LastResult report={last} empty="Bigman has not read your package sources yet." />}
      <ScheduleLine name="package_sources" ranAt={(check.data ?? last)?.created} busy={check.isPending} onCheck={() => check.mutate({ type: "package_sources" })} />
      <CheckStatus check={check} running="Reading package-source configuration" />
    </section>
  );
}
