import { useEffect, useLayoutEffect, useRef, useState } from 'react';

/** Quiet time after the last scroll event that counts as settled. */
const SETTLE_MS = 150;

interface Options {
  /** Off = a fixed row (the desktop week): no windowing, no scroll handling. */
  enabled: boolean;
  /** Items rendered at once, where the anchor sits in them, and how far a settled scroll may drift before the window shifts. */
  size: number;
  center: number;
  recenter: number;
  /** Items on screen at once. */
  visible: number;
  /** One item's laid-out width in the scroller. */
  itemWidth: (scroller: HTMLDivElement) => number;
  /** A scroll settled with this item at the left edge. */
  onSettle: (index: number) => void;
}

/**
 * A strip of equal-width items addressed by integer index — days, months —
 * that scrolls natively (`snap-x snap-mandatory` on the scroller) and never
 * runs out: the caller renders the `size` items from `start`, and once a
 * settled scroll drifts `recenter` items from `center` the window shifts under
 * it, the layout effect putting the scroll back before paint. `anchor` is the
 * index that belongs at the left edge: a new window lands it there at once, a
 * new anchor inside the window glides over.
 */
export function useSnapStrip(anchor: number, options: Options) {
  const opts = useRef(options);
  opts.current = options;
  const [start, setStart] = useState(anchor - options.center);
  const scrollRef = useRef<HTMLDivElement>(null);
  const shownStart = useRef<number | null>(null);

  useLayoutEffect(() => {
    const { enabled, size, center, visible, itemWidth } = opts.current;
    if (!enabled) return;
    const idx = anchor - start;
    if (idx < 0 || idx > size - visible) {
      setStart(anchor - center);
      return;
    }
    const el = scrollRef.current;
    const w = el ? itemWidth(el) : 0;
    if (!el || !w) return;
    if (shownStart.current !== start) {
      shownStart.current = start;
      el.scrollLeft = idx * w;
    } else if (Math.round(el.scrollLeft / w) !== idx) {
      el.scrollTo({ left: idx * w, behavior: 'smooth' });
    }
  }, [anchor, start]);

  const live = useRef({ start, anchor });
  live.current = { start, anchor };
  const settle = useRef(0);
  const onScroll = () => {
    if (!opts.current.enabled) return;
    clearTimeout(settle.current);
    settle.current = window.setTimeout(() => {
      const { center, recenter, itemWidth, onSettle } = opts.current;
      const el = scrollRef.current;
      const w = el ? itemWidth(el) : 0;
      if (!el || !w) return;
      const i = Math.round(el.scrollLeft / w);
      const at = live.current.start + i;
      if (at !== live.current.anchor) onSettle(at);
      if (Math.abs(i - center) >= recenter) setStart(live.current.start + i - center);
    }, SETTLE_MS);
  };
  useEffect(() => () => clearTimeout(settle.current), []);

  return { start, scrollRef, onScroll };
}
