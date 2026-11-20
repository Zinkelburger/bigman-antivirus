import { useLayoutEffect, useRef, useState } from "react";

/**
 * The height left for a list between where it starts and the foot of the page,
 * so the list fills the window instead of being a fixed box: on a tall window
 * it shows more rows, and on a short one the page is not asked to scroll a
 * list that also scrolls. Never less than `min`; below that the page scrolls.
 * Returns the ref to put on the element the list starts in, and the height.
 */
export function useRoomBelow<T extends HTMLElement = HTMLElement>(min: number) {
  const ref = useRef<T>(null);
  const [height, setHeight] = useState(Math.max(min, 560));
  useLayoutEffect(() => {
    const el = ref.current;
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
  }, [min]);
  return [ref, height] as const;
}
