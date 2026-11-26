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

describe("Overview with an incomplete last scan", () => {
  it("says what was not checked and why in one line under the entries to review, with the full account a click away", async () => {
    const { user } = renderWithDaemon(<OverviewPage />, "incomplete");
    expect(await screen.findByRole("heading", { name: "Findings to review: 13 entries, 5 rated High." })).toBeInTheDocument();
    // Never hidden: what is missing and why are said on the page itself.
    expect(await screen.findByText("Your last scan of /home/sam/Downloads is incomplete: 1 item not checked (size or count limit reached).")).toBeInTheDocument();
    // But the coverage list does not take over the page above the entries waiting for you.
    expect(screen.queryByText("What these checks can tell you")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Details" }));
    const panel = await screen.findByRole("dialog", { name: "Last scan" });
    expect(await within(panel).findByText("/home/sam/Downloads/backup.tar")).toBeInTheDocument();
  });
});

describe("Overview tiles", () => {
  it("announce a dialog only when they open the side panel, not when they switch tabs", async () => {
    renderWithDaemon(<OverviewPage />);
    // Last scan opens its report beside the page; Readiness, Hardening and (before its first check) Updates open another tab.
    expect(await screen.findByRole("button", { name: /^Last scan/ })).toHaveAttribute("aria-haspopup", "dialog");
    expect(await screen.findByRole("button", { name: /^Readiness/ })).not.toHaveAttribute("aria-haspopup");
    expect(await screen.findByRole("button", { name: /^Hardening/ })).not.toHaveAttribute("aria-haspopup");
    expect(await screen.findByRole("button", { name: /^Updates.*Not checked/ })).not.toHaveAttribute("aria-haspopup");
  });
});

describe("Overview guided steps", () => {
  beforeEach(() => localStorage.clear());

  it("lists only the steps a person still has to take, and says what runs on its own", async () => {
    const { user } = renderWithDaemon(<OverviewPage />, "empty");
    // One count, as the tile and the status strip count: four things, three of them yours.
    expect(await screen.findByRole("heading", { name: "4 things left to set up" })).toBeInTheDocument();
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
    expect(screen.getByRole("heading", { name: /things left to set up/ })).toBeInTheDocument();
  });

  it("is gone on a computer that is set up, and the tile says Ready", async () => {
    renderWithDaemon(<OverviewPage />, "calm");
    expect(await screen.findByRole("button", { name: /^Readiness.*Ready/ })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /left to set up/ })).not.toBeInTheDocument();
  });

  it("leaves what is left to the Readiness tile while entries wait for review", async () => {
    renderWithDaemon(<OverviewPage />, "managed");
    expect(await screen.findByRole("button", { name: /^Readiness.*2 things left.*Next: Look through your startup files/ })).toBeInTheDocument();
    await screen.findByRole("listbox", { name: /^Entries to review/ });
    expect(screen.queryByRole("heading", { name: /left to set up/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Join systemd-journal…" })).not.toBeInTheDocument();
  });

  it("is not shown while background checks are down, so it never claims they run", async () => {
    renderWithDaemon(<OverviewPage />, "disconnected");
    expect(await screen.findByText("Background checks are not running")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /left to set up/ })).not.toBeInTheDocument();
  });
});

describe("Overview entries to review", () => {
  it("pins them on top of the life list, highest first, saying what was found", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    const list = await screen.findByRole("listbox", { name: "Entries to review, then the last 24 hours" });
    const rows = within(list).getAllByRole("option").map((r) => r.textContent);
    // Seven of the fifteen, High before Review; the row after them opens the rest.
    expect(rows[0]).toContain("The container API is reachable on port 2375");
    expect(rows.slice(0, 6).every((t) => t.includes("High"))).toBe(true);
    expect(rows[6]).toContain("Review");
    expect(rows[7]).toContain("8 more entries to review, in Activity");
    // The sentence is the finding; the check that found it is the line under it.
    const inspected = within(list).getByRole("option", { name: /Downloads and executes code/ });
    expect(inspected).toHaveTextContent("Inspected /home/sam/Downloads/install-tool.sh");
    expect(inspected).not.toHaveTextContent("finding to review");
    // An entry to review is listed once: not again under its day.
    expect(within(list).getAllByRole("option", { name: /container API is reachable/ })).toHaveLength(1);
    await user.click(within(list).getByRole("option", { name: /8 more entries to review/ }));
    expect(useShell.getState()).toMatchObject({ tab: "activity", openOnly: true });
  });

  it("opens an entry beside the list, with Next to move through them", async () => {
    useShell.setState({ tab: "overview", openOnly: false });
    const { user } = renderWithDaemon(<OverviewPage />);
    const list = await screen.findByRole("listbox", { name: /^Entries to review/ });
    await user.click(within(list).getByRole("option", { name: /container API is reachable/ }));
    const panel = await screen.findByRole("dialog", { name: "The container API is reachable on port 2375" });
    // The decision is at the foot of the panel, after the evidence.
    const evidence = within(panel).getByText("Evidence");
    const mark = within(panel).getByRole("button", { name: "Mark as reviewed" });
    expect(evidence.compareDocumentPosition(mark) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await user.click(within(panel).getByRole("button", { name: "Next to review" }));
    expect(await screen.findByRole("dialog", { name: "Downloads and executes code" })).toBeInTheDocument();
    expect(useShell.getState().tab).toBe("overview");
  });
});
