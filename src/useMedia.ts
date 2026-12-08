import { useEffect, useState } from 'react';

function useMatchMedia(query: string): boolean {
  const [matches, setMatches] = useState(() => window.matchMedia(query).matches);

  useEffect(() => {
    const mq = window.matchMedia(query);
    const onChange = (e: MediaQueryListEvent) => setMatches(e.matches);
    mq.addEventListener('change', onChange);
    setMatches(mq.matches); // re-sync in case it changed before the listener attached
    return () => mq.removeEventListener('change', onChange);
  }, [query]);

  return matches;
}

/**
 * Below the phone breakpoint the app switches to the mobile layout: no sidebar,
 * no desktop taskbar, bottom tabs instead. A media query rather than a Tauri
 * platform check, so narrowing the desktop window exercises the Android layout.
 */
const MOBILE_QUERY = '(max-width: 768px)'; // = Tailwind `md`, checked by scripts/css-audit.mjs
export const useIsMobile = () => useMatchMedia(MOBILE_QUERY);

export const useIsCoarsePointer = () => useMatchMedia('(pointer: coarse)');

export const useIsWide = () => useMatchMedia('(min-width: 68.75rem)');
