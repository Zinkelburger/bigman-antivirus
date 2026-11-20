import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { closeActionDialog, useDrilldown, useToasts } from "@/design";
import { setDesktopShell, setTransport } from "@/ipc";
import { mockShell, mockTransport } from "@/mock/transport";
import { App } from "./App";
import { useShell } from "./store";

/** The whole app against a fresh in-memory daemon, as the window shows it. */
function renderApp(scenario = "findings") {
  setTransport(mockTransport(scenario, 0, 0));
  setDesktopShell(mockShell);
  useDrilldown.setState({ stack: [], opener: null });
  closeActionDialog();
  useToasts.setState({ toasts: [] });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return {
    user: userEvent.setup(),
    ...render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    ),
  };
}

const rail = () => screen.getByRole("navigation", { name: "Sections" });
const tab = (name: RegExp) => within(rail()).getByRole("button", { name });

beforeEach(() => {
  localStorage.clear();
  useShell.setState({ tab: "overview", protectView: "hardening", openOnly: false, protectDetail: null });
});

describe("Entries to review", () => {
  it("leads Overview with one row per open item, and every count drops the moment one is closed", async () => {
    const { user } = renderApp();
    // Eleven open items: repeats fold into one, Info entries are not counted, the one already reviewed is not either.
    expect(await screen.findByRole("heading", { name: "Findings to review: 11 entries, 5 rated High." })).toBeInTheDocument();
    const list = screen.getByRole("grid", { name: "Entries to review" });
    expect(within(list).getAllByRole("row").slice(1)).toHaveLength(11);
    const docker = within(list).getByRole("row", { name: /container API is reachable/ });
    expect(docker).toHaveTextContent("Listeners");
    // Every entry here was seen once, so there is no Seen column to read.
    expect(within(list).queryByRole("columnheader", { name: /Seen/ })).not.toBeInTheDocument();
    expect(within(list).queryByRole("row", { name: /beam\.smp/ })).not.toBeInTheDocument();
    await waitFor(() => expect(tab(/^Overview 11 to review/)).toBeInTheDocument());

    // A listener has no verb of its own: its panel offers Mark as reviewed.
    await user.click(docker);
    const panel = await screen.findByRole("dialog", { name: "The container API is reachable on port 2375" });
    expect(within(panel).getByText(/does not change its rating/)).toBeInTheDocument();
    await user.click(within(panel).getByRole("button", { name: "Mark as reviewed" }));
    expect(await screen.findByRole("heading", { name: "Findings to review: 10 entries, 4 rated High." })).toBeInTheDocument();
    expect(tab(/^Overview 10 to review/)).toBeInTheDocument();

    // Take back puts it back everywhere.
    await user.click(await screen.findByRole("button", { name: "Take back" }));
    expect(await screen.findByRole("heading", { name: "Findings to review: 11 entries, 5 rated High." })).toBeInTheDocument();
    expect(tab(/^Overview 11 to review/)).toBeInTheDocument();
  });

  it("counts each Protect sub-view's open items, and a decision there closes the entry", async () => {
    const { user } = renderApp();
    await screen.findByRole("heading", { name: /^Findings to review: 11 entries/ });
    const hardeningRow = within(screen.getByRole("grid", { name: "Entries to review" })).getByRole("row", { name: /The SSH server is on/ });
    // Decided in Protect › Hardening: the row opens the suggestion there.
    await user.click(hardeningRow);
    expect(useShell.getState()).toMatchObject({ tab: "protect", protectView: "hardening" });
    const tabs = await screen.findByRole("tablist", { name: "Protect" });
    expect(within(tabs).getByRole("tab", { name: "Hardening, 3 to review" })).toBeInTheDocument();
    expect(within(tabs).getByRole("tab", { name: "Files, 1 to review" })).toBeInTheDocument();
    expect(within(tabs).getByRole("tab", { name: "Running, 2 to review" })).toBeInTheDocument();
    expect(within(tabs).getByRole("tab", { name: "AI skills, 1 to review" })).toBeInTheDocument();
    expect(within(tabs).getByRole("tab", { name: "Updates" })).toBeInTheDocument();

    const panel = await screen.findByRole("dialog", { name: "Turn off the SSH server" });
    await user.click(within(panel).getByRole("button", { name: "Leave as it is…" }));
    const dialog = await screen.findByRole("dialog", { name: "Leave as it is: Turn off the SSH server" });
    await user.click(within(dialog).getByRole("button", { name: "Leave as it is" }));
    expect(await within(dialog).findByText("Left as it is. Bigman no longer counts it.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close dialog" }));
    await waitFor(() => expect(within(tabs).getByRole("tab", { name: "Hardening, 2 to review" })).toBeInTheDocument());
    expect(tab(/^Overview 10 to review/)).toBeInTheDocument();

    // Taking the decision back reopens it.
    await user.click(await within(panel).findByRole("button", { name: "Take back…" }));
    const again = await screen.findByRole("dialog", { name: "Take back: Turn off the SSH server" });
    await user.click(within(again).getByRole("button", { name: "Take back" }));
    expect(await within(again).findByText("Bigman suggests it again.")).toBeInTheDocument();
    await user.click(within(again).getByRole("button", { name: "Close dialog" }));
    await waitFor(() => expect(within(tabs).getByRole("tab", { name: "Hardening, 3 to review" })).toBeInTheDocument());
    expect(tab(/^Overview 11 to review/)).toBeInTheDocument();
  });

  it("closes a running-system entry when its row is marked as known, and reopens it when the mark is taken back", async () => {
    useShell.setState({ tab: "protect", protectView: "running" });
    const { user } = renderApp();
    const tabs = await screen.findByRole("tablist", { name: "Protect" });
    await waitFor(() => expect(within(tabs).getByRole("tab", { name: "Running, 2 to review" })).toBeInTheDocument());
    await user.click(await screen.findByRole("button", { name: "Check now" }));
    const grid = await screen.findByRole("grid", { name: "Running system" });
    await user.click(within(grid).getByRole("row", { name: /agent is told whenever/ }));
    const panel = await screen.findByRole("dialog", { name: "agent is told whenever /home/sam/.ssh changes" });
    await user.click(within(panel).getByRole("button", { name: "Mark as known…" }));
    const dialog = await screen.findByRole("dialog", { name: "Mark as known" });
    await user.click(await within(dialog).findByRole("button", { name: "Mark as known" }));
    expect(await within(dialog).findByText(/^Marked as known:/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close dialog" }));
    await waitFor(() => expect(within(tabs).getByRole("tab", { name: "Running, 1 to review" })).toBeInTheDocument());
    expect(tab(/^Overview 10 to review/)).toBeInTheDocument();

    await user.click(await within(panel).findByRole("button", { name: "Take back the mark…" }));
    const back = await screen.findByRole("dialog", { name: "Take back the mark" });
    await user.click(await within(back).findByRole("button", { name: "Take back" }));
    expect(await within(back).findByText(/^No longer marked as known:/)).toBeInTheDocument();
    await user.click(within(back).getByRole("button", { name: "Close dialog" }));
    await waitFor(() => expect(within(tabs).getByRole("tab", { name: "Running, 2 to review" })).toBeInTheDocument());
    expect(tab(/^Overview 11 to review/)).toBeInTheDocument();
  });

  it("filters Activity to the same entries, with no bulk seen action", async () => {
    const { user } = renderApp();
    await user.click(await screen.findByRole("button", { name: /^Activity/ }));
    const chip = await screen.findByRole("button", { name: /To review/ });
    expect(chip).toHaveTextContent("11");
    expect(screen.queryByRole("button", { name: "Mark all as seen" })).not.toBeInTheDocument();
    await user.click(chip);
    const rows = within(screen.getByRole("listbox", { name: "Activity" })).getAllByRole("option");
    expect(rows).toHaveLength(11);
    expect(rows.every((r) => r.textContent.includes("To review:"))).toBe(true);
  });

  it("is calm with nothing open: no badge, and the honest no-findings line", async () => {
    renderApp("calm");
    expect(await screen.findByText(/^No findings from these checks\. Ran at/)).toBeInTheDocument();
    expect(screen.queryByRole("grid", { name: "Entries to review" })).not.toBeInTheDocument();
    expect(tab(/^Overview$/)).toBeInTheDocument();
  });
});

describe("Calm when set up", () => {
  it("says nothing about canaries to someone who never set one up", async () => {
    renderApp("empty");
    expect(await screen.findByRole("button", { name: /^Readiness.*4 things left/ })).toBeInTheDocument();
    expect(screen.queryByText(/Canary files/)).not.toBeInTheDocument();
  });

  it("still says when canaries are set up and not watched, in Setup's one checklist", async () => {
    const { user } = renderApp("incomplete");
    await user.click(await screen.findByRole("button", { name: /things left to set up/ }));
    expect(await screen.findByRole("heading", { name: "Canary files are watched (not done)" })).toBeInTheDocument();
    expect(screen.getByText(/reads of your decoy files are not noticed/)).toBeInTheDocument();
  });

  it("counts the last scan's flagged files until they are in quarantine", async () => {
    const { user } = renderApp();
    const tile = await screen.findByRole("button", { name: /^Last scan/ });
    await waitFor(() => expect(tile).toHaveTextContent("1 file to review"));
    await user.click(tile);
    const panel = await screen.findByRole("dialog", { name: "Last scan" });
    await user.click(await within(panel).findByRole("button", { name: "Quarantine…" }));
    const dialog = await screen.findByRole("dialog", { name: "Quarantine a file" });
    await user.click(within(dialog).getByRole("button", { name: "Quarantine" }));
    expect(await within(dialog).findByText(/was removed from its folder/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close dialog" }));
    await user.keyboard("{Escape}");
    await waitFor(() => expect(tile).toHaveTextContent("In quarantine"));
    // Every flagged file is in quarantine, so the scan's entry closed with it.
    expect(tab(/^Overview 10 to review/)).toBeInTheDocument();
  });
});
