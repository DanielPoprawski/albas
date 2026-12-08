import { ToggleGroup } from 'radix-ui';
import type * as React from 'react';
import { cn } from '@/lib/utils';

/**
 * A row of square options sharing one border, the active one in solid accent.
 * The options collapse their shared edge with `-ml-px` so the active border sits
 * on top of its neighbour's instead of beside it. Radix owns the roving focus
 * (one Tab stop, arrows move) and the `data-state` the paint reads.
 */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  className,
  ...props
}: {
  options: { value: T; label: React.ReactNode }[];
  value: T;
  onChange: (value: T) => void;
  className?: string;
  'aria-label'?: string;
}) {
  return (
    <ToggleGroup.Root
      type="single"
      value={value}
      // Clicking the active option reports ''; a segmented control always has one on.
      onValueChange={(v) => v && onChange(v as T)}
      className={cn('inline-flex', className)}
      {...props}
    >
      {options.map((option) => (
        <ToggleGroup.Item
          key={option.value}
          value={option.value}
          className="relative -ml-px cursor-pointer border border-line bg-surface px-3 py-2 text-sm font-semibold leading-none text-ink-secondary transition-colors duration-150 first:ml-0 hover:bg-subtle hover:text-ink data-[state=on]:z-10 data-[state=on]:border-accent data-[state=on]:bg-accent data-[state=on]:text-on-accent"
        >
          {option.label}
        </ToggleGroup.Item>
      ))}
    </ToggleGroup.Root>
  );
}
