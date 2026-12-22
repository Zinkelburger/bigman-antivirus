import { screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { mockShell } from "@/mock/transport";
import { useShell, type SetupView } from "@/shell/store";
import { renderWithDaemon } from "@/test-utils";
import { SetupPage } from "./SetupPage";

beforeEach(() => useShell.setState({ setupView: "readiness" }));

/** Setup at one of its three views, against a fresh fixture daemon. */
function setup(view: SetupView, scenario?: string) {
  useShell.setState({ setupView: view });
  return renderWithDaemon(<SetupPage />, scenario);
}

describe("Setup views", () => {
  it("opens on readiness with what is left first, and what works folded to a line each", async () => {
    const { user } = setup("readiness");
    expect(await screen.findByText("2 things left to set up; 4 in place.")).toBeInTheDocument();
    const left = screen.getByRole("region", { name: "Left to set up" });
    expect(within(left).getAllByRole("heading", { level: 3 }).map((h) => h.textContent)).toEqual([
      "Nobody has looked through the startup files yet (not done)",
      "SELinux and AppArmor denials cannot be read (not done)",
    ]);
    // What is in place comes after it, and the two groups are siblings under the page's heading.
    const inPlace = screen.getByRole("region", { name: "In place" });
    expect(left.compareDocumentPosition(inPlace) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(inPlace).getByRole("heading", { name: "ClamAV is installed (done)", level: 3 })).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Settings" }));
    expect(await screen.findByRole("heading", { name: "Appearance", level: 2 })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Left to set up" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "What leaves this computer" }));
    expect(await screen.findByRole("heading", { name: "Sending records to a log collector", level: 2 })).toBeInTheDocument();
  });

  it("names background checks by what is missing when they are not running, as every item left to set up is", async () => {
    setup("readiness", "disconnected");
    expect(await screen.findByText("Background checks are not running, so nothing else can be checked yet.")).toBeInTheDocument();
    const left = screen.getByRole("region", { name: "Left to set up" });
    expect(within(left).getByRole("heading", { level: 3 })).toHaveTextContent("Background checks are not running (not done)");
    expect(screen.queryByRole("heading", { name: /^Background checks are running/ })).not.toBeInTheDocument();
  });
});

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
    const { user } = setup("settings");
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
  it("keeps only important findings on by default and saves a category change", async () => {
    const { user } = setup("settings");
    // Only the few findings worth an interruption are on; the rest is a choice.
    expect(await screen.findByRole("switch", { name: "Important findings" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("switch", { name: "Other findings" })).toHaveAttribute("aria-checked", "false");
    const connections = screen.getByRole("switch", { name: /New connections/ });
    expect(connections).toHaveAttribute("aria-checked", "false");
    await user.click(connections);
    expect(await screen.findByRole("switch", { name: /New connections/ })).toHaveAttribute("aria-checked", "true");
  });

  it("shows which sources cannot read and why", async () => {
    renderWithDaemon(<SetupPage />);
    expect((await screen.findAllByText(/not collected \(no permission to read\)/)).length).toBeGreaterThan(0);
    expect(screen.getByRole("heading", { name: "SELinux and AppArmor denials cannot be read (not done)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Let Bigman read denials…" })).toBeInTheDocument();
  });
});

describe("Setup usage log", () => {
  it("is off until turned on, and says where the file is and what it never holds", async () => {
    const { user } = setup("settings");
    const log = await screen.findByRole("switch", { name: "Keep a usage log" });
    expect(log).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText(/Never file names, addresses or what a finding was about/)).toBeInTheDocument();
    expect(screen.getByText("/home/sam/.local/share/bigman/usage.jsonl")).toBeInTheDocument();
    await user.click(log);
    await waitFor(() => expect(screen.getByRole("switch", { name: "Keep a usage log" })).toHaveAttribute("aria-checked", "true"));
  });
});

describe("Setup checks that run on their own", () => {
  it("turns the Downloads watch off and shows it as off, not as a gap", async () => {
    const { user } = setup("readiness");
    const source = async () => {
      const row = (await screen.findByText("New files in Downloads")).closest("li");
      if (!row) throw new Error("Downloads source missing");
      return row;
    };
    expect(within(await source()).getByText(/ran /)).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Settings" }));
    await user.click(await screen.findByRole("switch", { name: /Check new downloads/ }));
    await user.click(screen.getByRole("tab", { name: "Readiness" }));
    expect(await within(await source()).findByText(/· off/)).toBeInTheDocument();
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

  it("says what Bigman downloads on its own, and does not claim the network is used only when you ask", async () => {
    setup("leaves");
    expect(await screen.findByText(/^Public data only, once a day: your distribution's security data .* and ClamAV's malware signatures\./)).toBeInTheDocument();
    expect(screen.queryByText(/only checks you start/)).not.toBeInTheDocument();
  });
});

describe("Setup receipt preview", () => {
  it("previews the hook file before installing it, and offers to turn it off after", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const hook = (await screen.findByText("Package changes are shown before they run")).closest("li");
    if (!hook) throw new Error("hook item missing");
    await user.click(await within(hook).findByRole("button", { name: "Turn on…" }));
    const dialog = await screen.findByRole("dialog", { name: "Preview package changes before they happen" });
    expect(await within(dialog).findByText(/pre_transaction:::raise_error=1:\/usr\/bin\/bigman receipt --preview --manager dnf/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Install the hook" }));
    expect(await within(dialog).findByText(/Installed the hook/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(await screen.findByRole("button", { name: "Turn off…" })).toBeInTheDocument();
  });
});

describe("Setup: packages checked before an install", () => {
  it("shows the one line it adds before adding it, says a missing Bigman never blocks a command, and turns off again", async () => {
    const { user } = renderWithDaemon(<SetupPage />);
    const item = async () => {
      const li = (await screen.findByText("npm, pip and cargo packages are checked before an install")).closest("li");
      if (!li) throw new Error("guard item missing");
      return li;
    };
    await user.click(await within(await item()).findByRole("button", { name: "Turn on…" }));
    const dialog = await screen.findByRole("dialog", { name: "Check packages before they are installed" });
    expect(await within(dialog).findByText(/\+ \[ -r .*guard\.sh/)).toBeInTheDocument();
    expect(within(dialog).getByText(/has no answer, the command runs as always/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Turn on" }));
    expect(await within(dialog).findByText(/every terminal you open from now on/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(await within(await item()).findByRole("button", { name: "Turn off…" })).toBeInTheDocument();
  });
});

describe("Setup sending records", () => {
  it("says nothing is sent until you turn it on, previews a real record first, then lists every kind of record", async () => {
    const { user } = setup("leaves");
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
    expect(await screen.findByText("On: records are written to the system journal.")).toBeInTheDocument();
    // Not only entries and a heartbeat: decisions, starts and stops, and who and where, are said too.
    const sent = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(sent.some((t) => /^Every Activity entry, with its evidence/.test(t))).toBe(true);
    expect(sent.some((t) => /Passwords, tokens and keys Bigman recognises are replaced by a marker first\.$/.test(t))).toBe(true);
    expect(sent.some((t) => /^What you decide about an entry that is sent: .* your account name and the entry's sentence\.$/.test(t))).toBe(true);
    expect(sent.some((t) => /^Each change to a setting or to your organization's policy: the setting, its old and new value/.test(t))).toBe(true);
    expect(sent.some((t) => /^Bigman starting and stopping, .* a check or a destination that stops or starts working\.$/.test(t))).toBe(true);
    expect(sent.some((t) => /^A heartbeat every 5 minutes: that Bigman is running and for how long/.test(t))).toBe(true);
    expect(screen.getByText(/^Every record carries this computer's hostname and an ID derived from its machine ID \(never the machine ID itself\), your account name and user ID/)).toBeInTheDocument();
    expect(screen.getByText(/Whole files and Bigman's reports are not sent\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Also write a file…" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn off…" })).toBeInTheDocument();
  });

  it("shows a sink that cannot write as not sending, with its error, and as a readiness item left to set up", async () => {
    const { user } = setup("readiness", "incomplete");
    // Among what is left, and among the sources.
    expect(await screen.findByRole("heading", { name: "Records are not reaching your log collector (not done)" })).toBeInTheDocument();
    const row = (await screen.findByText("Sending records to the system journal")).closest("li");
    if (!row) throw new Error("export source missing");
    expect(within(row).getByText(/not sending/)).toBeInTheDocument();
    // Under the export section, with the error verbatim.
    await user.click(screen.getByRole("tab", { name: "What leaves this computer" }));
    await waitFor(() => expect(screen.getAllByText(/not sending; records wait and are retried/)).toHaveLength(1));
    expect(screen.getAllByText(/Cannot write to the journal at \/run\/systemd\/journal\/socket/).length).toBeGreaterThan(0);
  });

  it("previews turning off with the destinations it stops", async () => {
    const { user } = setup("leaves", "incomplete");
    await user.click(await screen.findByRole("button", { name: "Turn off…" }));
    const dialog = await screen.findByRole("dialog", { name: "Stop sending Bigman's records" });
    expect(await within(dialog).findByText(/stops writing records to the system journal/)).toBeInTheDocument();
  });
});

describe("Setup when an organization manages Bigman", () => {
  it("says above every view that Bigman is managed, how much is decided, what is received and who to ask", async () => {
    const { user } = setup("readiness", "managed");
    const summary = await screen.findByRole("region", { name: "Managed by your organization" });
    // One plain statement first: who manages it, how much it decides, what it receives.
    expect(summary).toHaveTextContent(
      "IT Security manages Bigman on this computer. It decides 5 settings, each shown in Settings with a lock, and receives every Activity entry, what you decide about them, changes to settings, and a status record every 5 minutes. Everything else is yours to decide.",
    );
    expect(summary).toHaveTextContent("Who to ask about these settings: IT Security · security@example.com · https://intranet.example/security.");
    expect(summary).toHaveTextContent("Bigman still runs as you, and you can stop it; your organization then sees that it stopped.");
    // It stays there on the other views, and its button opens the full account, which is not folded away.
    await user.click(screen.getByRole("tab", { name: "Settings" }));
    expect(screen.getByRole("region", { name: "Managed by your organization" })).toBeInTheDocument();
    await user.click(within(summary).getByRole("button", { name: "What it sets, and exactly what it receives" }));
    const details = (await screen.findByRole("heading", { name: "What your organization sets and receives" })).closest("li");
    if (!details) throw new Error("managed details missing");
    const text = details.textContent;
    expect(text).toMatch(/Checks that run on their own: it keeps Check new downloads and Check for security updates on\./);
    expect(text).toMatch(/Notifications: it keeps Important findings on\./);
    expect(text).toMatch(/Every Activity entry, with its evidence, up to 8 KiB each: file paths \(and so user and project names\)/);
    expect(text).toMatch(/What you decide about an entry that is sent/);
    expect(text).toMatch(/Every record carries this computer's hostname .* Whole files and Bigman's reports are not sent\./);
    expect(text).toMatch(/Records are written to the system journal on this computer, where a log collector picks them up/);
    expect(text).toMatch(/Your organization decides sending to the system journal and whether evidence is included\./);
    // A line of the file Bigman cannot apply is named as it is written, with why, not folded into a sentence.
    expect(text).toMatch(/1 line of the file is not used, so that setting stays yours:checks\.watch_everything · this version of Bigman does not know this setting/);
    expect(text).toMatch(/You can stop it in Readiness; your organization then sees a last record saying it stopped/);
    expect(text).toMatch(/The settings come from \/etc\/bigman\/policy\.toml/);
    // The list of what is sent is said once on the page.
    expect(screen.getAllByText(/^Every record carries this computer's hostname/)).toHaveLength(1);
    expect(screen.getByText("What is sent is listed above.")).toBeInTheDocument();
  });

  it("leaves a change to your account's groups to the organization", async () => {
    setup("readiness", "managed");
    expect(await screen.findByText(/Reading them needs your account in the group that may read the system journal\. On this computer that is for IT Security to decide\./)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Let Bigman read denials…" })).not.toBeInTheDocument();
  });

  it("shows each locked setting as its state, not as a switch, and still lets you change the others", async () => {
    const { user } = setup("settings", "managed");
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
    setup("leaves", "managed");
    expect(await screen.findByText("On: records are written to the system journal.")).toBeInTheDocument();
    expect(screen.getByText("Set by your organization: sending to the system journal and whether evidence is included.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Turn off…" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Also write a file…" })).toBeEnabled();
  });

  it("says plainly when the organization's file is there but not used, and locks nothing", async () => {
    const { user } = setup("leaves", "managed-error");
    const summary = await screen.findByRole("region", { name: "Your organization's settings file is not used" });
    expect(summary).toHaveTextContent(/is there, but Bigman does not use it, because someone other than root could change it\./);
    const panel = (await screen.findByRole("heading", { name: "Why your organization's settings file is not used" })).closest("li");
    if (!panel) throw new Error("panel missing");
    expect(within(panel).getByText(/mode 0664/)).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Settings" }));
    expect(await screen.findByRole("switch", { name: "Check new downloads" })).toBeEnabled();
    expect(screen.queryByText(/Set by your organization/)).not.toBeInTheDocument();
  });

  it("shows no panel when there is no policy file", async () => {
    setup("settings");
    expect(await screen.findByRole("switch", { name: "Check new downloads" })).toBeEnabled();
    expect(screen.queryByRole("heading", { name: /organization/ })).not.toBeInTheDocument();
  });
});
