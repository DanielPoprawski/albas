import { Popover as PopoverPrimitive } from 'radix-ui';
import type * as React from 'react';

import { cn } from '@/lib/utils';

/**
 * A small anchored panel — the calendar's month/year picker. Radix owns the
 * hard parts (outside click, Escape, focus return, collision-aware
 * placement); this only paints it in the app's own vocabulary: the `panel`
 * hairline surface with the `pop` shadow, sharp corners, no arrow.
 */
function Popover({ ...props }: React.ComponentProps<typeof PopoverPrimitive.Root>) {
  return <PopoverPrimitive.Root data-slot="popover" {...props} />;
}

function PopoverTrigger({ ...props }: React.ComponentProps<typeof PopoverPrimitive.Trigger>) {
  return <PopoverPrimitive.Trigger data-slot="popover-trigger" {...props} />;
}

function PopoverContent({
  className,
  align = 'start',
  sideOffset = 4,
  ...props
}: React.ComponentProps<typeof PopoverPrimitive.Content>) {
  return (
    <PopoverPrimitive.Portal>
      <PopoverPrimitive.Content
        data-slot="popover-content"
        align={align}
        sideOffset={sideOffset}
        className={cn(
          'z-50 panel shadow-pop p-3 data-[state=open]:animate-[pop_150ms_ease-out_both] data-[state=closed]:animate-[pop_120ms_ease-in_reverse_both] motion-reduce:animate-none',
          className,
        )}
        {...props}
      />
    </PopoverPrimitive.Portal>
  );
}

/**
 * A controlled popover anchored to whatever it wraps (a sidebar row, a swatch
 * button), so a menu item and the element itself can both open it. `asChild`
 * anchors on the child directly; without it a plain div wraps the child, which
 * lets two of these nest on one row.
 */
function AnchoredPopover({
  open,
  onOpenChange,
  asChild,
  children,
  content,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  asChild?: boolean;
  children: React.ReactNode;
  content: React.ReactNode;
}) {
  return (
    <PopoverPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <PopoverPrimitive.Anchor asChild={asChild}>{children}</PopoverPrimitive.Anchor>
      <PopoverContent align="start" className="w-auto">
        {content}
      </PopoverContent>
    </PopoverPrimitive.Root>
  );
}

export { AnchoredPopover, Popover, PopoverContent, PopoverTrigger };
