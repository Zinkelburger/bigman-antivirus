import { screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { useShell } from "@/shell/store";
import { renderWithDaemon } from "@/test-utils";
import { OverviewPage } from "./OverviewPage";

/** The checks, every entry and the recent list are under Show more; most tests here read those. */
beforeEach(() => useShell.setState({ overviewMore: true }));

describe("Overview at first sight", () => {
  beforeEach(() => {
    localStorage.clear();
    useShell.setState({ tab: "overview", overviewMore: false });
  });

  it("leads with what to look at first and says how much can wait, with everything else one press away", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    expect(await screen.findByRole("heading", { name: "2 things to look at first" })).toBeInTheDocument();
    // What waits is counted with its rating, never understated.
    expect(screen.getByText("13 entries, 4 rated High, can wait.")).toBeInTheDocument();
    const first = within(screen.getByRole("list", { name: "Look at first" })).getAllByRole("button").map((b) => b.textContent);
    expect(first).toHaveLength(2);
    expect(first[0]).toContain("The container API is reachable on port 2375");
    expect(first[1]).toContain("invoice-copy.zip in Downloads matches a ClamAV signature");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Readiness/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show more" }));
    expect(await screen.findByRole("listbox", { name: /^Entries to review/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show less" })).toHaveAttribute("aria-expanded", "true");
    // Remembered for the next launch.
    expect(localStorage.getItem("bigman.overview-more")).toBe("1");
  });

  it("opens one of them with its evidence and decision", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    await user.click(await screen.findByRole("button", { name: /container API is reachable/ }));
    const panel = await screen.findByRole("dialog", { name: "The container API is reachable on port 2375" });
    await user.click(within(panel).getByRole("button", { name: "Mark as reviewed" }));
    expect(await screen.findByRole("heading", { name: "1 thing to look at first" })).toBeInTheDocument();
  });

  it("still says what an incomplete scan did not check", async () => {
    renderWithDaemon(<OverviewPage />, "incomplete");
    expect(await screen.findByText(/^Your last scan of .* is incomplete: 1 item not checked/)).toBeInTheDocument();
  });
});

describe("Overview notifications", () => {
  beforeEach(() => useShell.setState({ tab: "overview", overviewMore: false }));
  const level = (name: string) => screen.findByRole("radio", { name });

  it("starts at Important only and changes in one press", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    expect(await level("Important only")).toBeChecked();
    await user.click(await level("Quiet"));
    await waitFor(async () => expect(await level("Quiet")).toBeChecked());
    expect(screen.getByText("Nothing pops up. Entries wait here.")).toBeInTheDocument();
    // Quiet has nothing to pause.
    expect(screen.queryByRole("button", { name: "Pause for 1 hour" })).not.toBeInTheDocument();
    // Arrow keys move the choice, as in any radio group.
    (await level("Quiet")).focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(async () => expect(await level("Important only")).toBeChecked());
  });

  it("pauses for an hour and resumes", async () => {
    const { user } = renderWithDaemon(<OverviewPage />);
    await user.click(await screen.findByRole("button", { name: "Pause for 1 hour" }));
    expect(await screen.findByText(/^Paused until .*Nothing pops up until then\.$/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Resume now" }));
    expect(await screen.findByRole("button", { name: "Pause for 1 hour" })).toBeInTheDocument();
  });

  it("does not offer a level an organization's settings rule out", async () => {
    renderWithDaemon(<OverviewPage />, "managed");
    // The policy keeps findings on, so Quiet cannot be chosen.
    expect(await level("Quiet")).toBeDisabled();
    expect(screen.getByText("Some of these are set by your organization.")).toBeInTheDocument();
  });
});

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

  it("shows one step at a time, with the rest in Setup", async () => {
    useShell.setState({ tab: "overview", overviewMore: false });
    const { user } = renderWithDaemon(<OverviewPage />, "empty");
    expect(await screen.findByRole("heading", { name: "Install ClamAV" })).toBeInTheDocument();
    expect(screen.getByText(/^2 more after this\. Bigman finishes one other thing on its own\.$/)).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Look through your startup files" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Install ClamAV…" }));
    const dialog = await screen.findByRole("dialog", { name: "Install optional tools" });
    await user.click(await within(dialog).findByRole("button", { name: "Install" }));
    await within(dialog).findByText(/Installed clamav/);
    await user.click(within(dialog).getByRole("button", { name: "Close dialog" }));
    // Done: the next one takes its place.
    await waitFor(() => expect(screen.queryByRole("button", { name: "Install ClamAV…" })).not.toBeInTheDocument());
    expect(screen.getByText("Next to set up")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open Setup" }));
    expect(useShell.getState()).toMatchObject({ tab: "setup", setupView: "readiness" });
  });

  it("is gone on a computer that is set up, and the tile says Ready", async () => {
    renderWithDaemon(<OverviewPage />, "calm");
    expect(await screen.findByRole("button", { name: /^Readiness.*Ready/ })).toBeInTheDocument();
    expect(screen.queryByText("Next to set up")).not.toBeInTheDocument();
  });

  it("leaves what is left to the Readiness tile while entries wait for review", async () => {
    renderWithDaemon(<OverviewPage />, "managed");
    expect(await screen.findByRole("button", { name: /^Readiness.*2 things left.*Next: Look through your startup files/ })).toBeInTheDocument();
    await screen.findByRole("listbox", { name: /^Entries to review/ });
    expect(screen.queryByText("Next to set up")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Join systemd-journal…" })).not.toBeInTheDocument();
  });

  it("is not shown while background checks are down, so it never claims they run", async () => {
    renderWithDaemon(<OverviewPage />, "disconnected");
    expect(await screen.findByText("Background checks are not running")).toBeInTheDocument();
    expect(screen.queryByText("Next to set up")).not.toBeInTheDocument();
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
