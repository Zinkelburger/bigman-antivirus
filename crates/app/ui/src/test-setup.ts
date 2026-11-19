import "@testing-library/jest-dom/vitest";
import { configure } from "@testing-library/react";

// findBy and waitFor wait for React to render after the fixture daemon answers.
// That takes milliseconds on an idle machine and can take seconds on a loaded
// one; one second (the default) made correct tests fail under load. A real
// failure still fails, after this long.
configure({ asyncUtilTimeout: 15_000 });

// jsdom has no canvas; charts detect this and render their text summary only.
HTMLCanvasElement.prototype.getContext = () => null;

// jsdom has no matchMedia; uPlot and the theme listener only need the shape.
window.matchMedia = (query: string) =>
  ({
    matches: false,
    media: query,
    onchange: null,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    dispatchEvent: () => false,
  }) as unknown as MediaQueryList;

// jsdom does no layout. Virtualized lists size their viewport from the scroll
// element's client box, so give every element a desktop-sized one or no rows render.
Object.defineProperties(HTMLElement.prototype, {
  clientHeight: { configurable: true, get: () => 768 },
  clientWidth: { configurable: true, get: () => 1024 },
});

// Virtualized rows measure themselves (`data-index`) by offsetHeight; jsdom reports
// 0, which makes a virtualizer render every row. Give measured rows a row's height.
Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
  configurable: true,
  get(this: HTMLElement) {
    return this.hasAttribute("data-index") ? 40 : 0;
  },
});
