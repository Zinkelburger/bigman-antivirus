import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { TimelineEntry } from "../timeline";
import { Timeline } from "./Timeline";

const now = 1_795_100_000;
const entry = (i: number): TimelineEntry => ({
  id: String(i),
  at: now - i * 60,
  summary: `entry ${String(i)}`,
  source: "network",
  severity: "info",
  firstSeen: false,
  count: 1,
  firstAt: now - i * 60,
});

describe("Timeline frame", () => {
  it("ends on a whole row, so no entry is cut by its bottom edge", () => {
    // Rows measure 40 px here (test-setup); a 130 px frame holds three whole rows
    // (the day heading and two entries), not three and a quarter.
    render(<Timeline label="Life list" entries={Array.from({ length: 20 }, (_, i) => entry(i))} now={now} height={130} />);
    const frame = screen.getByRole("listbox", { name: "Life list" }).parentElement;
    expect(frame).toHaveStyle({ maxHeight: `${String(3 * 40 + 2)}px` });
  });

  it("is only as tall as its rows when they all fit", () => {
    render(<Timeline label="Short" entries={[entry(0)]} now={now} height={420} />);
    const frame = screen.getByRole("listbox", { name: "Short" }).parentElement;
    expect(frame).toHaveStyle({ maxHeight: `${String(2 * 40 + 2)}px` });
  });
});
