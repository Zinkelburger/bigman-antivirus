import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { ActionDialogHost, closeActionDialog, Toaster, useDrilldown, useToasts } from "@/design";
import { Drilldown } from "@/design/components/Drilldown";
import { setDesktopShell, setTransport } from "@/ipc";
import { mockShell, mockTransport } from "@/mock/transport";

/** Renders a page against a fresh in-memory daemon with no simulated delays. */
export function renderWithDaemon(node: ReactNode, scenario = "findings") {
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
        {node}
        <Drilldown />
        <ActionDialogHost />
        <Toaster />
      </QueryClientProvider>,
    ),
  };
}

/**
 * A DataTable's width at the minimum window: 960 px less the 192 px rail and the
 * page's two 24 px gutters. jsdom does no layout, so column widths are added up here.
 */
export const NARROWEST_TABLE = 960 - 192 - 48;

/** The width each column without a fixed width gets in `table` at `width` px, as the browser's fixed table layout shares it. */
export function freeColumnWidth(table: HTMLElement, width = NARROWEST_TABLE): number {
  const widths = [...table.querySelectorAll("col")].map((c) => c.style.width);
  const fixed = widths.reduce((sum, w) => sum + (w.endsWith("rem") ? parseFloat(w) * 16 : w.endsWith("%") ? (parseFloat(w) / 100) * width : 0), 0);
  const free = widths.filter((w) => w === "").length;
  return free === 0 ? 0 : (width - fixed) / free;
}

/** The header of each column of `table` that has no fixed width. */
export function freeColumns(table: HTMLElement): string[] {
  const widths = [...table.querySelectorAll("col")].map((c) => c.style.width);
  return [...table.querySelectorAll("th")].filter((_, i) => widths[i] === "").map((th) => th.textContent);
}
