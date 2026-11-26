import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useRoomBelow } from "./room";

/** A list whose start mounts only once its data has arrived, as Activity's does. */
function LateList() {
  const [loaded, setLoaded] = useState(false);
  const [ref, height] = useRoomBelow(320);
  return (
    <main>
      <button type="button" onClick={() => setLoaded(true)}>
        Load
      </button>
      {loaded && <div ref={ref} data-testid="start" />}
      <output>{height}</output>
    </main>
  );
}

describe("useRoomBelow", () => {
  beforeEach(() => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    // The list starts 100 px down a 768 px page (the client height the test setup gives every element).
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return { top: this.dataset.testid === "start" ? 100 : 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0, toJSON: () => ({}) };
    });
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("measures a list start that mounts after the first render", async () => {
    render(<LateList />);
    expect(screen.getByRole("status")).toHaveTextContent("560");
    await userEvent.click(screen.getByRole("button", { name: "Load" }));
    // 768 - 100 - 20: the room left between the list's start and the foot of the page.
    expect(screen.getByRole("status")).toHaveTextContent("648");
  });
});
