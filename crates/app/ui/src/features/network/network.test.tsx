import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { freeColumns, freeColumnWidth, renderWithDaemon } from "@/test-utils";
import { NetworkPage } from "./NetworkPage";

describe("Network", () => {
  it("lists the most exposed listener first and opens it to its findings", async () => {
    const { user } = renderWithDaemon(<NetworkPage />);
    const table = await screen.findByRole("grid", { name: "Listening programs" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows[0]).toHaveTextContent("dockerd");
    expect(rows[0]).toHaveTextContent("High");
    await user.click(rows[0] as HTMLElement);
    const panel = await screen.findByRole("dialog", { name: "dockerd on port 2375" });
    // Findings sit in the panel with their evidence and what to do, worst first.
    expect(within(panel).getByText("The container API is reachable on port 2375")).toBeInTheDocument();
    expect(within(panel).getByText(/Use the local socket instead/)).toBeInTheDocument();
  });

  it("keeps room for the program's name at the minimum window", async () => {
    renderWithDaemon(<NetworkPage />);
    const table = await screen.findByRole("grid", { name: "Listening programs" });
    // The program is what a row is about: it gets the room the other columns leave,
    // enough for "A system program (root)" at 960 x 600, not one letter and an ellipsis.
    expect(freeColumns(table)).toEqual(["Program"]);
    expect(freeColumnWidth(table)).toBeGreaterThanOrEqual(12 * 16);
  });

  it("counts the listeners with an entry to review, and one is marked as reviewed where it is listed", async () => {
    const { user } = renderWithDaemon(<NetworkPage />);
    // Three listeners are rated and one has an entry to review; the other two are said, not counted.
    expect(await screen.findByText("Findings to review: 1 listening program.")).toBeInTheDocument();
    // Only what is certain is said about them; the table marks the one a recorded decision covers.
    expect(screen.getByText(/2 more are rated Review or High and do not wait for review\./)).toBeInTheDocument();
    const table = screen.getByRole("grid", { name: "Listening programs" });
    const beam = within(table).getByText("beam.smp").closest("tr");
    if (!(beam instanceof HTMLElement)) throw new Error("beam.smp row missing");
    expect(beam).toHaveTextContent("Dealt with");
    const ssh = within(table).getByText("A system program (root)").closest("tr");
    expect(ssh).not.toHaveTextContent("Dealt with");
    // A verb that cannot be read as "dockerd is open on port 2375".
    expect(screen.queryByRole("button", { name: /^Open dockerd/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Look at dockerd on port 2375" }));
    const panel = await screen.findByRole("dialog", { name: "dockerd on port 2375" });
    await user.click(within(panel).getByRole("button", { name: "Mark as reviewed" }));
    expect(await within(panel).findByRole("status")).toHaveTextContent("Marked as reviewed. It no longer counts.");
    const line = await screen.findByText(/^Nothing here waits for review\. 3 listening programs are rated Review or High\.$/);
    // Calm green sits only beside a calm sentence, never beside programs rated Review or High.
    expect(line.querySelector(".bg-calm")).toBeNull();
  });

  it("puts the calm dot beside the calm sentence when no listener is rated", async () => {
    renderWithDaemon(<NetworkPage />, "empty");
    const line = await screen.findByText(/^No findings from the listener rules\./);
    expect(line.querySelector(".bg-calm")).not.toBeNull();
  });

  it("marks connections first seen in the last day", async () => {
    const { user } = renderWithDaemon(<NetworkPage />);
    await user.click(await screen.findByText(/^Connections your programs have open right now \(\d+\)$/));
    const table = await screen.findByRole("grid", { name: "Your programs' connections" });
    const curl = within(table).getByText("curl").closest("tr");
    if (!(curl instanceof HTMLElement)) throw new Error("curl row missing");
    expect(within(curl).getByText("First seen")).toBeInTheDocument();
    const firefox = within(table).getAllByText("firefox")[0]?.closest("tr");
    if (!(firefox instanceof HTMLElement)) throw new Error("firefox row missing");
    expect(within(firefox).queryByText("First seen")).toBeNull();
  });
});

describe("Network connections", () => {
  it("opens a connection to what Bigman recorded about it", async () => {
    const { user } = renderWithDaemon(<NetworkPage />);
    await user.click(await screen.findByText(/^Connections your programs have open right now \(\d+\)$/));
    const table = await screen.findByRole("grid", { name: "Your programs' connections" });
    await user.click(within(table).getByText("curl"));
    const panel = await screen.findByRole("dialog", { name: "curl to 93.184.215.14:443" });
    expect(within(panel).getByText("93.184.215.x")).toBeInTheDocument();
  });
});
