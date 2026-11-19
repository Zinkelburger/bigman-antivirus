import { screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { useShell } from "@/shell/store";
import { renderWithDaemon } from "@/test-utils";
import { OverviewPage } from "./OverviewPage";

describe("Overview updates tile", () => {
  it("opens Protect > Updates before the first check", async () => {
    useShell.setState({ tab: "overview", protectView: "running" });
    const { user } = renderWithDaemon(<OverviewPage />);
    await user.click(await screen.findByRole("button", { name: /^Updates.*Not checked/ }));
    expect(useShell.getState()).toMatchObject({ tab: "protect", protectView: "updates" });
  });

  it("says nothing is listed, not that the system is safe", async () => {
    renderWithDaemon(<OverviewPage />, "calm");
    expect(await screen.findByRole("button", { name: /^Updates.*No updates listed/ })).toBeInTheDocument();
  });
});

describe("Overview guided steps", () => {
  beforeEach(() => localStorage.clear());

  it("lists only the steps a person still has to take, and says what runs on its own", async () => {
    const { user } = renderWithDaemon(<OverviewPage />, "empty");
    expect(await screen.findByRole("heading", { name: "3 steps left to finish setting up Bigman" })).toBeInTheDocument();
    expect(screen.getByText(/compares your startup files, and downloads security data and malware signatures once a day/)).toBeInTheDocument();
    const steps = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(steps.some((t) => t.includes("Install ClamAV"))).toBe(true);
    expect(steps.some((t) => t.includes("Look through your startup files"))).toBe(true);
    expect(steps.some((t) => t.includes("Let Bigman read SELinux and AppArmor denials"))).toBe(true);
    // Nothing a schedule covers is a step: no checkup, no signature update, no comparison button to press first.
    expect(screen.queryByRole("button", { name: "Run checkup" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Update signatures" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Install ClamAV…" }));
    const dialog = await screen.findByRole("dialog", { name: "Install optional tools" });
    await user.click(await within(dialog).findByRole("button", { name: "Install" }));
    await within(dialog).findByText(/Installed clamav/);
    await user.click(within(dialog).getByRole("button", { name: "Close dialog" }));
    expect(await screen.findByRole("heading", { name: "2 steps left to finish setting up Bigman" })).toBeInTheDocument();
  });

  it("is gone on a computer that is set up, and the tile says Ready", async () => {
    renderWithDaemon(<OverviewPage />, "calm");
    expect(await screen.findByRole("button", { name: /^Readiness.*Ready/ })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /to finish setting up Bigman/ })).not.toBeInTheDocument();
  });

  it("says Bigman is managed, and still asks for what only the person can decide", async () => {
    renderWithDaemon(<OverviewPage />, "managed");
    expect(await screen.findByText(/Your organization manages it on this computer and set which of these run/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Look through the list" })).toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("is not shown while background checks are down, so it never claims they run", async () => {
    renderWithDaemon(<OverviewPage />, "disconnected");
    expect(await screen.findByText("Background checks are not running")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /to finish setting up Bigman/ })).not.toBeInTheDocument();
  });
});
