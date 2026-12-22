import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { closeActionDialog, useDrilldown, useToasts } from "@/design";
import { setDesktopShell, setTransport, type Request, type UsageEntry } from "@/ipc";
import { mockShell, mockTransport } from "@/mock/transport";
import { App } from "./App";
import { useShell } from "./store";
import { controlName } from "./usage";

/** The app with the usage log on or off, and every entry it sends. */
async function renderLogged(on: boolean) {
  const mock = mockTransport("findings", 0, 0);
  await mock.request({ type: "set_usage_log", on });
  const sent: UsageEntry[] = [];
  setTransport({
    ...mock,
    request: (request: Request, token?: string) => {
      if (request.type === "add_usage") sent.push(...request.entries);
      return mock.request(request, token);
    },
  });
  setDesktopShell(mockShell);
  useDrilldown.setState({ stack: [], opener: null });
  closeActionDialog();
  useToasts.setState({ toasts: [] });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "2 things to look at first" });
  return { user: userEvent.setup(), sent, close: () => act(() => view.unmount()) };
}

beforeEach(() => {
  localStorage.clear();
  useShell.setState({ tab: "overview", overviewMore: false, protectView: null, setupView: "readiness", activityView: "entries" });
});
afterEach(() => vi.useRealTimers());

describe("Usage log", () => {
  it("waits for the window to show when Bigman starts in the tray", async () => {
    const state = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    const { sent, close } = await renderLogged(true);
    state.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    const before = [...sent];
    close();
    state.mockRestore();
    expect(before).toEqual([]);
    expect(sent.map((e) => `${e.kind} ${e.name}`)).toEqual(["open window", "view overview"]);
  });

  it("records views and presses by Bigman's own names, never what a finding is about", async () => {
    const { user, sent, close } = await renderLogged(true);
    await user.click(screen.getByRole("button", { name: /invoice-copy\.zip/ }));
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Show more" }));
    await user.click(screen.getByRole("button", { name: /^Setup/ }));
    close();
    const log = sent.map((e) => `${e.kind} ${e.name}`);
    expect(log.slice(0, 2)).toEqual(["open window", "view overview"]);
    expect(log).toContain("press row in Look at first");
    expect(log).toContain("press Show more");
    expect(log).toContain("view setup/readiness");
    expect(JSON.stringify(sent)).not.toMatch(/invoice|Downloads|\/home/);
    expect(sent.every((e) => e.by === "you")).toBe(true);
  });

  it("collects nothing while it is off", async () => {
    const { user, sent, close } = await renderLogged(false);
    await user.click(screen.getByRole("button", { name: "Show more" }));
    close();
    expect(sent).toEqual([]);
  });

  it("names a control by its label, with figures left out", () => {
    document.body.innerHTML = `<button id="a">3 more entries</button><button id="b" aria-label="Close panel"><i id="i"></i></button><button id="c">${"long ".repeat(30)}</button><p id="d">text</p>`;
    const name = (id: string) => controlName(document.getElementById(id));
    expect(name("a")).toBe("# more entries");
    expect(name("i")).toBe("Close panel");
    expect(name("c")).toBe("button");
    expect(name("d")).toBeNull();
  });
});
