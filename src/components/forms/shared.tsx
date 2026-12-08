import { type ReactNode, useId } from 'react';
import { cn } from '@/lib/utils';
import { COLOR_CLASSES, COLOR_KEYS, COLOR_LABELS, DEFAULT_COLOR } from '../../colors';
import type { ColorKey } from '../../types';
import { Checkbox } from '../ui/checkbox';
import { AnchoredPopover } from '../ui/popover';

/* The shared text-input skin: the `field-input` utility (App.css), which bakes in its own `:focus` border. */
export const inputClass = 'field-input';

/**
 * Colour picker: the twelve `ColorKey`s, plus an "Auto" cell when the caller
 * allows null (a seed inheriting its last tag's colour). Two rows of seven
 * fixed-size cells — a finger's width on a phone — since a popover sized to
 * its content gives unsized grid tracks nothing to stretch into.
 */
export function ColorPicker({
  value,
  onChange,
  allowAuto,
  auto,
}: {
  value: ColorKey | null;
  onChange: (key: ColorKey | null) => void;
  /** Offer the Auto cell (value null). */
  allowAuto?: boolean;
  /** What Auto currently resolves to, drawn in the Auto cell. */
  auto?: ColorKey;
}) {
  const cell = (key: ColorKey | null, label: string, paint: ColorKey) => (
    <button
      key={key ?? 'auto'}
      type="button"
      title={label}
      aria-pressed={value === key}
      onClick={() => onChange(key)}
      className={cn(
        'size-8 max-md:size-10 border transition-all',
        COLOR_CLASSES[paint].bg,
        key === null ? 'border-dashed border-line-strong' : COLOR_CLASSES[paint].line,
        value === key
          ? 'ring-2 ring-ink/70 ring-offset-1 ring-offset-transparent scale-110'
          : 'opacity-70 hover:opacity-100 hover:scale-110',
      )}
    />
  );

  return (
    <div className="grid w-max grid-cols-7 items-center gap-2">
      {allowAuto && cell(null, 'Auto', auto ?? DEFAULT_COLOR)}
      {COLOR_KEYS.map((key) => cell(key, COLOR_LABELS[key], key))}
    </div>
  );
}

export function CheckboxRow({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  hint?: string;
}) {
  // htmlFor works here because a <button type="button"> is a labelable element, so the whole
  // row still toggles the box the way the native input did
  const id = useId();

  return (
    <label
      htmlFor={id}
      className="flex items-start gap-sm cursor-pointer p-sm bg-subtle hover:bg-subtle-strong transition-colors"
    >
      <Checkbox id={id} checked={checked} onCheckedChange={(v) => onChange(v === true)} className="mt-0.5" />
      <span>
        <span className="block text-sm text-ink font-medium">{label}</span>
        {hint && <span className="block text-xs text-ink-muted">{hint}</span>}
      </span>
    </label>
  );
}

/** A `ColorPicker` anchored to whatever it wraps — a sidebar row or the modal's colour dot. */
export function ColorPopover({
  open,
  onOpenChange,
  children,
  ...picker
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  value: ColorKey | null;
  onChange: (key: ColorKey | null) => void;
  allowAuto?: boolean;
  auto?: ColorKey;
  children: ReactNode;
}) {
  return (
    <AnchoredPopover open={open} onOpenChange={onOpenChange} asChild content={<ColorPicker {...picker} />}>
      {children}
    </AnchoredPopover>
  );
}
