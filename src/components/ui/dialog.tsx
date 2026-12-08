import { Dialog as DialogPrimitive } from 'radix-ui';
import * as React from 'react';

import { cn } from '@/lib/utils';

/**
 * Radix's Root, plus the Android hardware back button: a history entry is
 * pushed while the dialog is open — `WryActivity` only intercepts back when
 * the WebView can go back, so with nothing on the stack it exited the app —
 * and popping it (back) closes the dialog. Closing any other way pops the
 * entry again so the stack stays balanced.
 */
function Dialog({ open, onOpenChange, ...props }: React.ComponentProps<typeof DialogPrimitive.Root>) {
  const change = React.useRef(onOpenChange);
  change.current = onOpenChange;
  React.useEffect(() => {
    if (!open) return;
    let popped = false;
    const onPop = () => {
      popped = true;
      change.current?.(false);
    };
    window.history.pushState({ albasModal: true }, '');
    window.addEventListener('popstate', onPop);
    return () => {
      window.removeEventListener('popstate', onPop);
      if (!popped) window.history.back();
    };
  }, [open]);
  return <DialogPrimitive.Root data-slot="dialog" open={open} onOpenChange={onOpenChange} {...props} />;
}

function DialogPortal({ ...props }: React.ComponentProps<typeof DialogPrimitive.Portal>) {
  return <DialogPrimitive.Portal data-slot="dialog-portal" {...props} />;
}

/*
 * forwardRef, unlike the generated version. shadcn now targets React 19, where
 * a function component takes `ref` as an ordinary prop; this project is on
 * React 18, so Radix's <Presence> ref lands on nothing and React warns. The
 * ref is what Presence uses to watch the exit animation, so it matters beyond
 * the console noise.
 */
const DialogOverlay = React.forwardRef<
  React.ComponentRef<typeof DialogPrimitive.Overlay>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Overlay>
>(function DialogOverlay({ className, ...props }, ref) {
  return (
    <DialogPrimitive.Overlay
      ref={ref}
      data-slot="dialog-overlay"
      className={cn(
        // bg-scrim, not the stock bg-black/50: this app's scrim is a theme
        // variable and carries a blur, and a literal black would not follow
        // the light theme.
        'fixed inset-x-0 top-0 bottom-8 z-50 bg-scrim backdrop-blur-[0.25rem] max-md:bottom-0 data-[state=open]:animate-[fade_150ms_ease-out_both] data-[state=closed]:animate-[fade_150ms_ease-in_reverse_both] motion-reduce:animate-none',
        className,
      )}
      {...props}
    />
  );
});

/**
 * A small confirm/pick dialog: a centred `surface` card with the modal
 * shadow, laid out as a plain block (each caller stacks its own children
 * with margins). Width belongs to the call site — `max-w-[min(22rem,…)]`.
 * No close button: every dialog here offers its own Cancel, and the scrim
 * and Escape close it as well.
 *
 * `sheet` is the Add/Edit modal's shape instead: a wide card near the top on
 * the desktop whose column scrolls, a full-screen sheet below the phone
 * breakpoint. Children bring their own padding.
 */
function DialogContent({
  className,
  children,
  sheet = false,
  ...props
}: React.ComponentProps<typeof DialogPrimitive.Content> & { sheet?: boolean }) {
  return (
    <DialogPortal data-slot="dialog-portal">
      <DialogOverlay />
      <DialogPrimitive.Content
        data-slot="dialog-content"
        className={cn(
          'fixed z-50 border border-line bg-surface text-ink shadow-modal data-[state=open]:animate-[pop_200ms_ease-out_both] data-[state=closed]:animate-[pop_150ms_ease-in_reverse_both] motion-reduce:animate-none',
          sheet
            ? 'top-[6vh] left-1/2 flex max-h-[88dvh] w-[52rem] max-w-[calc(100%-3rem)] -translate-x-1/2 flex-col overflow-y-auto max-md:inset-0 max-md:h-dvh max-md:max-h-none max-md:w-full max-md:max-w-none max-md:translate-x-0 max-md:border-0'
            : 'top-[50%] left-[50%] block w-full max-w-[calc(100%-2rem)] translate-x-[-50%] translate-y-[-50%] p-md',
          className,
        )}
        {...props}
      >
        {children}
      </DialogPrimitive.Content>
    </DialogPortal>
  );
}

function DialogTitle({ className, ...props }: React.ComponentProps<typeof DialogPrimitive.Title>) {
  return (
    <DialogPrimitive.Title
      data-slot="dialog-title"
      className={cn('text-base font-heading font-normal text-ink mb-md', className)}
      {...props}
    />
  );
}

function DialogDescription({ className, ...props }: React.ComponentProps<typeof DialogPrimitive.Description>) {
  return (
    <DialogPrimitive.Description
      data-slot="dialog-description"
      className={cn('text-sm text-ink-muted mb-md', className)}
      {...props}
    />
  );
}

export { Dialog, DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogTitle };
