import * as React from 'react';

import { cn } from '@/lib/utils';

export type ButtonVariant = 'primary' | 'ghost';
export type ButtonSize = 'sm' | 'md';
export type IconButtonVariant = 'ghost' | 'accent2';

const VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-accent text-on-accent border border-accent hover:bg-accent-hover hover:border-accent-hover',
  ghost: 'bg-transparent text-ink-secondary border border-transparent hover:bg-subtle hover:text-ink',
};

const SIZES: Record<ButtonSize, string> = {
  sm: 'px-2 py-2',
  md: 'px-3 py-2',
};

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant = 'primary', size = 'md', type = 'button', ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      data-slot="button"
      className={cn(
        'inline-flex items-center justify-center gap-2 text-sm font-semibold leading-none',
        'cursor-pointer transition-colors duration-150 select-none',
        'disabled:pointer-events-none',
        VARIANTS[variant],
        SIZES[size],
        className,
      )}
      {...props}
    />
  ),
);
Button.displayName = 'Button';

const ICON_VARIANTS: Record<IconButtonVariant, string> = {
  ghost: 'icon-btn',
  accent2:
    'size-7 items-center justify-center border-0 bg-accent-2 text-on-accent-2 transition-colors duration-150 hover:bg-accent',
};

export interface IconButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: IconButtonVariant;
}

export const IconButton = React.forwardRef<HTMLButtonElement, IconButtonProps>(
  ({ className, variant = 'ghost', type = 'button', ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      data-slot="icon-button"
      className={cn(
        'inline-flex shrink-0 cursor-pointer disabled:pointer-events-none',
        ICON_VARIANTS[variant],
        className,
      )}
      {...props}
    />
  ),
);
IconButton.displayName = 'IconButton';
