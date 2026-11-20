import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { mockShell } from "@/mock/transport";
import { renderWithDaemon } from "@/test-utils";
import { SetupPage } from "./SetupPage";

describe("Setup", () => {
  it("previews a tool installation before anything runs", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const lynis = (await screen.findByText("Lynis")).closest("li");
    if (!lynis) throw new Error("Lynis row missing");
    await user.click(within(lynis).getByRole("button", { name: "Install…" }));
    const dialog = await screen.findByRole("dialog", { name: "Install optional tools" });
    expect(await within(dialog).findByText(/dnf install -y lynis/)).toBeInTheDocument();
    expect(within(dialog).getByText("org.bigman.admin.tool-install.lynis")).toBeInTheDocument();
  });

  it("connects Firefox without an ID, and Chrome only with a valid one", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const connect = await screen.findByRole("button", { name: "Connect…" });
    expect(connect).toBeEnabled();
    const field = screen.getByLabelText("Chrome extension ID (optional)");
    await user.type(field, "abc");
    expect(connect).toBeDisabled();
    await user.clear(field);
    await user.type(field, "abcdefghijklmnopabcdefghijklmnop");
    expect(connect).toBeEnabled();
    await user.click(connect);
    const dialog = await screen.findByRole("dialog", { name: "Connect the browser extension" });
    expect(await within(dialog).findByText(/Firefox, and Chrome extension abcdefghijklmnopabcdefghijklmnop/)).toBeInTheDocument();
  });
});

describe("Setup on a build without the Bigman package", () => {
  it("says why the package-manager hook cannot be turned on instead of offering it", async () => {
    renderWithDaemon(<SetupPage />, "incomplete");
    const hook = (await screen.findByText("Package changes are shown before they run")).closest("li");
    if (!hook) throw new Error("hook item missing");
    expect(await within(hook).findByText(/needs the Bigman package for your distribution/)).toBeInTheDocument();
    expect(within(hook).queryByRole("button", { name: "Turn on…" })).not.toBeInTheDocument();
  });

  it("offers the hook where the package is installed, through a preview of the root change", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const hook = (await screen.findByText("Package changes are shown before they run")).closest("li");
    if (!hook) throw new Error("hook item missing");
    await user.click(await within(hook).findByRole("button", { name: "Turn on…" }));
    const dialog = await screen.findByRole("dialog", { name: "Preview package changes before they happen" });
    expect(await within(dialog).findByText("org.bigman.admin.hook-install")).toBeInTheDocument();
  });
});

describe("Setup: who starts bigmand at login", () => {
  it("on a managed computer, says the administrator starts it for everyone and offers no button", async () => {
    renderWithDaemon(<SetupPage />, "managed");
    const item = (await screen.findByText("Bigman starts when you log in")).closest("li");
    if (!item) throw new Error("login item missing");
    expect(await within(item).findByText(/administrator starts background checks.* for every account/)).toBeInTheDocument();
    expect(within(item).queryByRole("button", { name: /services/ })).not.toBeInTheDocument();
    expect(within(item).getByText(/never downloads twice in a day/)).toBeInTheDocument();
  });

  it("otherwise offers to install the services, which turn on the package's units", async () => {
    renderWithDaemon(<SetupPage />);
    const item = (await screen.findByText("Bigman starts when you log in")).closest("li");
    if (!item) throw new Error("login item missing");
    expect(await within(item).findByText(/^Off: background checks start when you first open Bigman/)).toBeInTheDocument();
    expect(within(item).getByRole("button", { name: "Install services…" })).toBeInTheDocument();
  });
});

describe("Setup notifications", () => {
  it("keeps findings on by default and saves a category change", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const findings = await screen.findByRole("switch", { name: /Findings to review/ });
    expect(findings).toHaveAttribute("aria-checked", "true");
    const connections = screen.getByRole("switch", { name: /New connections/ });
    expect(connections).toHaveAttribute("aria-checked", "false");
    await user.click(connections);
    expect(await screen.findByRole("switch", { name: /New connections/ })).toHaveAttribute("aria-checked", "true");
  });

  it("shows which sources cannot read and why", async () => {
    renderWithDaemon(<SetupPage />);
    expect((await screen.findAllByText(/not collected \(no permission to read\)/)).length).toBeGreaterThan(0);
    expect(screen.getByRole("heading", { name: "Bigman can read everything it checks (not done)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Join systemd-journal…" })).toBeInTheDocument();
  });
});

describe("Setup checks that run on their own", () => {
  it("turns the Downloads watch off and shows it as off, not as a gap", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const row = (await screen.findByText("New files in Downloads")).closest("li");
    if (!row) throw new Error("Downloads source missing");
    expect(within(row).getByText(/ran /)).toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: /Check new downloads/ }));
    expect(await within(row).findByText(/· off/)).toBeInTheDocument();
  });

  it("stops background checks from Setup, after saying what stops and what does not", async () => {
    const stop = vi.spyOn(mockShell, "stopAndQuit");
    const { user } = renderWithDaemon(<SetupPage />);
    await user.click(await screen.findByRole("button", { name: "Stop background checks…" }));
    const dialog = await screen.findByRole("dialog", { name: "Stop background checks" });
    expect(within(dialog).getByText(/new downloads\s+and project folders are not checked/)).toBeInTheDocument();
    expect(stop).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Stop and quit Bigman" }));
    expect(stop).toHaveBeenCalledOnce();
    stop.mockRestore();
  });

  it("does not claim the network is used only when you ask", async () => {
    renderWithDaemon(<SetupPage />);
    expect(await screen.findByText(/daily security-update check/)).toBeInTheDocument();
    expect(screen.queryByText(/only checks you start/)).not.toBeInTheDocument();
  });
});

describe("Setup receipt preview", () => {
  it("previews the hook file before installing it, and offers to turn it off after", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    await user.click(await screen.findByRole("button", { name: "Turn on…" }));
    const dialog = await screen.findByRole("dialog", { name: "Preview package changes before they happen" });
    expect(await within(dialog).findByText(/pre_transaction:::raise_error=1:\/usr\/bin\/bigman receipt --preview --manager dnf/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Install the hook" }));
    expect(await within(dialog).findByText(/Installed the hook/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(await screen.findByRole("button", { name: "Turn off…" })).toBeInTheDocument();
  });
});

describe("Setup sending records", () => {
  it("says nothing is sent until you turn it on, and previews a real record first", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    expect(await screen.findByText("Off: Bigman sends nothing off this computer.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Send to the system journal…" }));
    const dialog = await screen.findByRole("dialog", { name: "Send Bigman's records to a log collector" });
    expect(await within(dialog).findByText(/"schema": "bigman.event\/1"/)).toBeInTheDocument();
    expect(within(dialog).getByText(/SYSLOG_IDENTIFIER=bigman/)).toBeInTheDocument();
    expect(within(dialog).getByText(/earlier Activity is not sent/)).toBeInTheDocument();
    expect(screen.getByText("Off: Bigman sends nothing off this computer.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Start sending" }));
    expect(await within(dialog).findByText(/Sending to the system journal\./)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(
      await screen.findByText("On: every Activity entry, and a heartbeat every 5 minutes, go to the system journal."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Also write a file…" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn off…" })).toBeInTheDocument();
  });

  it("shows a sink that cannot write as not sending, with its error, beside the sources", async () => {
    renderWithDaemon(<SetupPage />, "incomplete");
    // Under the export section with the error verbatim, among the sources, and as a readiness item not done.
    await waitFor(() => expect(screen.getAllByText(/not sending; records wait and are retried/)).toHaveLength(2));
    expect(screen.getAllByText(/Cannot write to the journal at \/run\/systemd\/journal\/socket/).length).toBeGreaterThan(0);
    expect(screen.getByRole("heading", { name: "Records are being written for your log collector (not done)" })).toBeInTheDocument();
    const row = screen.getByText("Sending records to the system journal").closest("li");
    if (!row) throw new Error("export source missing");
    expect(within(row).getByText(/not sending/)).toBeInTheDocument();
  });

  it("previews turning off with the destinations it stops", async () => {
    const { user } = renderWithDaemon(<SetupPage />, "incomplete");
    await user.click(await screen.findByRole("button", { name: "Turn off…" }));
    const dialog = await screen.findByRole("dialog", { name: "Stop sending Bigman's records" });
    expect(await within(dialog).findByText(/stops writing records to the system journal/)).toBeInTheDocument();
  });
});

describe("Setup when an organization manages Bigman", () => {
  it("says first that Bigman is managed, what is fixed, what is sent and where, who to ask, and that it runs as you", async () => {
    renderWithDaemon(<SetupPage />, "managed");
    const panel = (await screen.findByRole("heading", { name: "Managed by your organization" })).closest("li");
    // The details sit in a disclosure under the statement: present, one click away.
    if (!panel) throw new Error("managed panel missing");
    expect(panel.parentElement?.firstElementChild).toBe(panel);
    const text = panel.textContent;
    // One plain statement first: who manages it, how much it decides, what it receives.
    expect(text).toMatch(/IT Security manages Bigman on this computer\. It decides 5 settings, shown below as set by your organization, and receives every Activity entry and a heartbeat every 5 minutes\. Everything else is yours to decide\./);
    expect(text).toMatch(/Checks that run on their own: it keeps Check new downloads and Check for security updates on\./);
    expect(text).toMatch(/Notifications: it keeps Findings to review on\./);
    expect(await within(panel).findByText(/What is sent: every Activity entry, with its evidence/)).toBeInTheDocument();
    expect(text).toMatch(/are written to the system journal on this computer, where your organization's log collector can pick them up/);
    expect(text).toMatch(/Whole files and Bigman's reports are not sent\./);
    expect(text).toMatch(/Your organization fixes sending to the system journal and whether evidence is included\./);
    expect(text).toMatch(/checks\.watch_everything \(not something this version of Bigman knows\)/);
    expect(text).toMatch(/Bigman still runs as you, and you can stop it; your organization then sees that it stopped\./);
    expect(text).toMatch(/You can stop it under Bigman's readiness; your organization then sees a last record saying it stopped/);
    expect(text).toMatch(/Who to ask about these settings: IT Security · security@example\.com · https:\/\/intranet\.example\/security\./);
    expect(text).toMatch(/The settings come from \/etc\/bigman\/policy\.toml/);
  });

  it("shows each locked setting as its state, not as a switch, and still lets you change the others", async () => {
    const { user } = renderWithDaemon(<SetupPage />, "managed");
    expect(await screen.findByText("Check for security updates")).toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: "Check new downloads" })).not.toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: /Findings to review/ })).not.toBeInTheDocument();
    expect(screen.getAllByText("On. Set by your organization.").length).toBe(3);
    const projects = screen.getByRole("switch", { name: "Check new project folders" });
    expect(projects).toBeEnabled();
    await user.click(projects);
    expect(await screen.findByRole("switch", { name: "Check new project folders" })).toHaveAttribute("aria-checked", "false");
    const connections = screen.getByRole("switch", { name: /New connections/ });
    expect(connections).toBeEnabled();
  });

  it("does not offer export changes the policy forbids, and says which are fixed", async () => {
    renderWithDaemon(<SetupPage />, "managed");
    expect(await screen.findByText("On: every Activity entry, and a heartbeat every 5 minutes, go to the system journal.")).toBeInTheDocument();
    expect(screen.getByText("Set by your organization: sending to the system journal and whether evidence is included.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Turn off…" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Also write a file…" })).toBeEnabled();
  });

  it("says plainly when the organization's file is there but not used, and locks nothing", async () => {
    renderWithDaemon(<SetupPage />, "managed-error");
    const panel = (await screen.findByRole("heading", { name: "Your organization's settings file is not used" })).closest("li");
    if (!panel) throw new Error("panel missing");
    expect(panel.textContent).toMatch(/is there, but Bigman does not use it, because someone other than root could change it\./);
    expect(within(panel).getByText(/mode 0664/)).toBeInTheDocument();
    expect(await screen.findByRole("switch", { name: "Check new downloads" })).toBeEnabled();
    expect(screen.queryByText(/Set by your organization/)).not.toBeInTheDocument();
  });

  it("shows no panel when there is no policy file", async () => {
    renderWithDaemon(<SetupPage />);
    expect(await screen.findByRole("switch", { name: "Check new downloads" })).toBeEnabled();
    expect(screen.queryByRole("heading", { name: /organization/ })).not.toBeInTheDocument();
  });
});
