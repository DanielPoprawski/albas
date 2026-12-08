import type { CSSProperties, ReactNode } from 'react';

import { cn } from '@/lib/utils';

/**
 * The uppercase micro-heading above a grouped list — the Lists page's "Habits" /
 * "Tasks". `tracking-*`/`font-*`/`text-*` utilities in `className` compose over
 * the base recipe regardless of class order.
 */
export function SectionHeading({
  count,
  className,
  style,
  children,
}: {
  /** A trailing count badge, e.g. "Completed 3". Omit for a plain heading. */
  count?: number;
  className?: string;
  /** A category's accent colour — overrides the default muted ink. */
  style?: CSSProperties;
  children: ReactNode;
}) {
  return (
    <h3
      className={cn(
        'text-xs font-semibold text-ink-muted uppercase tracking-wider flex items-center gap-xs',
        className,
      )}
      // dynamic: pass-through for a category's own colour
      style={style}
    >
      {children}
      {count != null && <span className="text-ink-muted font-normal">{count}</span>}
    </h3>
  );
}
