import { type ClassValue, clsx } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

// The @theme font sizes in App.css. Unregistered, tailwind-merge reads
// `text-micro` as a colour and drops it whenever a `text-<colour>` follows.
const twMerge = extendTailwindMerge({ extend: { theme: { text: ['micro', 'meta', 'ui', 'h1'] } } });

/** Merge conditional class names, letting later Tailwind utilities win. */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/**
 * "Ada Lovelace" → "AL"; a single word gives its first letter. One
 * implementation for the status bar and Settings' Profile avatar, which
 * draw the same initials from the same account name.
 */
export function initialsOf(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return '?';
  return (parts[0][0] + (parts.length > 1 ? parts[parts.length - 1][0] : '')).toUpperCase();
}

/**
 * What to show for a caught `unknown`. Rust commands reject with a plain
 * string, `fetch` and our own code throw `Error`s; anything else gets the
 * fallback rather than "[object Object]".
 */
export function errorMessage(err: unknown, fallback = 'Something went wrong.'): string {
  if (err instanceof Error) return err.message || fallback;
  if (typeof err === 'string') return err.trim() || fallback;
  return fallback;
}

/** Enter/Space on a `role="button"` element, but only when that element itself has focus (not a control inside it). */
export function onRowKey(
  e: { target: EventTarget; currentTarget: EventTarget; key: string; preventDefault(): void },
  action: () => void,
) {
  if (e.target !== e.currentTarget) return;
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault();
    action();
  }
}

/**
 * True when applying `patch` to `base` would change nothing — field by field,
 * structurally (arrays and nested objects compared by content). Lets an edit
 * form skip a no-op update, which would otherwise bump `updated_at` and sync.
 */
export function samePatch<T extends object>(patch: Partial<T>, base: T): boolean {
  return (Object.keys(patch) as (keyof T)[]).every(
    (k) => JSON.stringify(patch[k] ?? null) === JSON.stringify(base[k] ?? null),
  );
}
