import { screen, waitFor, within } from "@testing-library/react";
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
    // One count, as the tile and the status strip count: four things, three of them yours.
    expect(await screen.findByRole("heading", { name: "4 things left before Bigman is fully working" })).toBeInTheDocument();
    expect(screen.getByText(/Of these, 3 are for you, one Bigman finishes on its own\./)).toBeInTheDocument();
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
    await waitFor(() => expect(screen.queryByRole("button", { name: "Install ClamAV…" })).not.toBeInTheDocument());
    expect(screen.getByRole("heading", { name: /things left before Bigman is fully working/ })).toBeInTheDocument();
  });

  it("is gone on a computer that is set up, and the tile says Ready", async () => {
    renderWithDaemon(<OverviewPage />, "calm");
    expect(await screen.findByRole("button", { name: /^Readiness.*Ready/ })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /before Bigman is fully working/ })).not.toBeInTheDocument();
  });

  it("says Bigman is managed, folds under the entries to review, and asks only for what the person can decide", async () => {
    const { user } = renderWithDaemon(<OverviewPage />, "managed");
    expect(await screen.findByText(/one is for you, one is for whoever looks after this computer/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show the steps" }));
    expect(await screen.findByText(/Your organization manages it on this computer and set which of these run/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Join systemd-journal…" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Look through the list" })).toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("is not shown while background checks are down, so it never claims they run", async () => {
    renderWithDaemon(<OverviewPage />, "disconnected");
    expect(await screen.findByText("Background checks are not running")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /before Bigman is fully working/ })).not.toBeInTheDocument();
  });
});

describe("Overview entries to review", () => {
  it("ends the table on a whole row and shows the rest on request", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    const grid = await screen.findByRole("grid", { name: "Entries to review" });
    // Six rows of 56 px under the 35 px header and border: no row is cut in half.
    expect(grid.parentElement).toHaveStyle({ maxHeight: `${String(35 + 6 * 56)}px` });
    await user.click(screen.getByRole("button", { name: "Show all 11 entries" }));
    expect(grid.parentElement).toHaveStyle({ maxHeight: `${String(35 + 11 * 56)}px` });
    expect(screen.getByRole("button", { name: "Show the first 6" })).toHaveAttribute("aria-expanded", "true");
  });
});
