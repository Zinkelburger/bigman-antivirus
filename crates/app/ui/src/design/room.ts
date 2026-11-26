import { useCallback, useLayoutEffect, useState } from "react";

/**
 * The height left for a list between where it starts and the foot of the page,
 * so the list fills the window instead of being a fixed box: on a tall window
 * it shows more rows, and on a short one the page is not asked to scroll a
 * list that also scrolls. Never less than `min`; below that the page scrolls.
 * Returns the ref to put on the element the list starts in, and the height.
 * The ref is a callback, so an element that mounts later (after its data
 * loads) is measured when it appears, not only one there on the first render.
 */
export function useRoomBelow(min: number) {
  const [el, setEl] = useState<HTMLElement | null>(null);
  const ref = useCallback((node: HTMLElement | null) => setEl(node), []);
  const [height, setHeight] = useState(Math.max(min, 560));
  useLayoutEffect(() => {
    const main = el?.closest("main");
    if (!el || !main || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      // Where the list starts within the scrolled page, whatever is above it.
      const top = el.getBoundingClientRect().top - main.getBoundingClientRect().top + main.scrollTop;
      setHeight(Math.max(min, Math.floor(main.clientHeight - top - 20)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(main);
    // What sits above the list changes height as data arrives; its container says when.
    if (el.parentElement) observer.observe(el.parentElement);
    return () => observer.disconnect();
  }, [el, min]);
  return [ref, height] as const;
}
