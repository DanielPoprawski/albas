import { type ComponentType, type ReactNode, type RefObject, useRef, useState } from 'react';
import { cn } from '@/lib/utils';
import { COLOR_CLASSES, DEFAULT_COLOR } from '../colors';
import { useApp } from '../context/AppContext';
import { REMINDER_QUICK, reminderLabel } from '../reminders';
import { bySort, keywordMatches, movedEnd, nextSort } from '../seedLogic';
import { TAG_ICONS } from '../tagIcons';
import type { ColorKey } from '../types';
import { useIsCoarsePointer } from '../useMedia';
import { FIELD_ROW, type FieldKey, PLACEHOLDER, type Props } from './addModal/catalog';
import { type DraftApi, useDraft } from './addModal/draft';
import { DateField } from './forms/DateField';
import { NlDateSuggestion } from './forms/NlDateSuggestion';
import { RepeatField } from './forms/RepeatField';
import { ColorPicker, ColorPopover } from './forms/shared';
import { Marked } from './Highlighted';
import { ROUTINE_OPTIONS } from './habits/habitModel';
import { Button, IconButton } from './ui/button';
import { Checkbox } from './ui/checkbox';
import { Dialog, DialogContent, DialogTitle } from './ui/dialog';
import { Icon } from './ui/icon';
import { Segmented } from './ui/segmented';
import { Select } from './ui/select';
import { StarButton } from './ui/star';
import { Dot } from './ui/tag';

const LEAD_UNITS = [
  { value: 'minutes', label: 'minutes before', mult: 1 },
  { value: 'hours', label: 'hours before', mult: 60 },
  { value: 'days', label: 'days before', mult: 1440 },
  { value: 'weeks', label: 'weeks before', mult: 10_080 },
] as const;

/** Each optional field's row; `time` and `ends` live inside the When block instead. */
const ROWS: Partial<Record<FieldKey, ComponentType<{ d: DraftApi }>>> = {
  repeat: RepeatRow,
  target: TargetRow,
  routine: RoutineRow,
  list: ListRow,
  tags: TagsRow,
  location: LocationRow,
  remind: RemindRow,
  notes: NotesRow,
};

/**
 * One modal, two modes. **Create** builds a seed out of the checkbox, the
 * When block and the option rows; **edit** seeds those same rows from the
 * stored seed, saves back over it, and puts Delete in the footer. Leaving
 * either way saves — only Cancel throws the draft away. A wide two-pane card
 * on the desktop, a full-screen sheet on the phone.
 */
export function AddModal(props: Props) {
  const d = useDraft(props);
  const coarse = useIsCoarsePointer();
  const titleRef = useRef<HTMLInputElement>(null);

  return (
    <Dialog open onOpenChange={(open) => !open && d.dismiss()}>
      <DialogContent
        sheet
        aria-describedby={undefined}
        // A touch keyboard covering half the sheet, or an edit whose text is
        // already what the user wants, is not worth stealing focus for.
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          if (!d.edit && !coarse) titleRef.current?.focus();
        }}
      >
        <div className="flex items-center justify-between gap-3 px-4 pt-4 max-md:border-b max-md:border-line max-md:pb-3">
          <DialogTitle className="mb-0 font-heading text-base font-semibold tracking-[-0.01em]">
            {d.edit ? 'Edit' : 'New'}
          </DialogTitle>
          <IconButton
            aria-label="Close"
            onClick={d.dismiss}
            className="border-0 size-[1.625rem] text-ink-muted hover:bg-subtle hover:text-ink max-md:size-10"
          >
            <Icon name="close" size="micro" />
          </IconButton>
        </div>

        {/* Two panes on the desktop: the seed's concrete details on the left, the options menu on the right.
            Below `md` the aside is gone and a strip of `+` chips does that job. */}
        <div className="flex max-md:flex-col">
          <div className="flex min-w-0 flex-1 flex-col gap-3 px-4 pt-4 pb-1">
            <TitleRow d={d} inputRef={titleRef} />
            {/* Appears the moment a date/time phrase is recognised in the title,
                disappears the moment it's applied (the phrase is stripped) or dismissed. */}
            {d.suggestion && (
              <NlDateSuggestion
                suggestion={d.suggestion}
                onApply={d.applySuggestion}
                onDismiss={d.dismissSuggestion}
                className={cn(FIELD_ROW, '-mt-2')}
              />
            )}
            <WhenBlock d={d} />
            {d.options.map((o) => {
              const Row = ROWS[o.key];
              return Row && d.has(o.key) ? <Row key={o.key} d={d} /> : null;
            })}
            <PhoneChips d={d} />
            {d.error && <p className="form-message text-danger">{d.error}</p>}
          </div>
          <OptionsAside d={d} />
        </div>

        <Footer d={d} />
      </DialogContent>
    </Dialog>
  );
}

/** The doable checkbox, the colour dot, the title (with its date phrase and tag keywords marked), the star. */
function TitleRow({ d, inputRef }: { d: DraftApi; inputRef: RefObject<HTMLInputElement> }) {
  const { tags } = useApp();
  const [colorOpen, setColorOpen] = useState(false);
  const mirror = useRef<HTMLDivElement>(null);
  // What the title will set: the date phrase, and each keyword that adds a tag on save.
  const marks = [
    ...(d.suggestion
      ? [
          {
            index: d.suggestion.matched.index,
            length: d.suggestion.matched.text.length,
            className: 'bg-accent-tint border-b-2 border-accent',
          },
        ]
      : []),
    ...keywordMatches(d.draft.title, tags).map((m) => ({
      index: m.index,
      length: m.length,
      className: cn(COLOR_CLASSES[m.tag.color].tint, COLOR_CLASSES[m.tag.color].line, 'border-b-2'),
    })),
  ];

  return (
    <div className="flex items-center gap-2">
      <Checkbox
        checked={d.draft.doable}
        onCheckedChange={(v) => d.setDoable(v === true)}
        aria-label="Can be ticked off"
        title={d.draft.doable ? 'Can be ticked off' : 'Just on the calendar'}
      />
      <ColorPopover
        open={colorOpen}
        onOpenChange={setColorOpen}
        value={d.draft.color}
        onChange={(color) => {
          d.patch({ color });
          setColorOpen(false);
        }}
        allowAuto
        auto={d.autoColor}
      >
        <button
          type="button"
          aria-label="Colour"
          title={d.draft.color ? 'Colour' : 'Colour (automatic)'}
          onClick={() => setColorOpen((v) => !v)}
          className="icon-btn shrink-0"
        >
          <Dot color={d.draft.color ?? d.autoColor} size={14} />
        </button>
      </ColorPopover>
      {/* The highlights sit behind the transparent input in a mirror of its
          text box, so a pixel of drift can only shift a wash, never the text. */}
      <div className="relative min-w-0 flex-1">
        <div
          ref={mirror}
          aria-hidden
          className="pointer-events-none absolute inset-0 overflow-hidden whitespace-pre border-b-2 border-transparent pt-1 pb-2 text-lg font-medium text-transparent"
        >
          <Marked text={d.draft.title} marks={marks} />
        </div>
        <input
          ref={inputRef}
          value={d.draft.title}
          onChange={(e) => d.patch({ title: e.target.value })}
          onScroll={(e) => {
            if (mirror.current) mirror.current.scrollLeft = e.currentTarget.scrollLeft;
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              d.submit();
            }
          }}
          placeholder={PLACEHOLDER}
          className="relative w-full border-0 border-b-2 border-line bg-transparent pt-1 pb-2 text-lg font-medium text-ink transition-colors duration-150 placeholder:text-ink-muted focus:border-accent"
        />
      </div>
      <StarButton
        important={d.draft.important}
        onToggle={() => d.patch({ important: !d.draft.important })}
        size="primary"
      />
    </div>
  );
}

/** When: always shown. The time and the end join it as options. */
function WhenBlock({ d }: { d: DraftApi }) {
  const { draft } = d;
  const timeInput = (label: string, value: string, set: (v: string) => void) => (
    <input
      type="time"
      aria-label={label}
      className="field-input w-auto"
      value={value}
      onChange={(e) => {
        set(e.target.value);
        d.patch({ dateTouched: true });
      }}
    />
  );
  return (
    <div className={cn(FIELD_ROW, 'flex-col items-stretch gap-2 p-3 bg-page border border-line')}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="micro-label w-[2.875rem] shrink-0">{d.clearable ? 'Due' : 'When'}</span>
        <DateField
          className="flex-1 min-w-[8rem]"
          aria-label="Date"
          value={draft.date}
          allowEmpty={d.clearable}
          placeholder={d.clearable ? 'anytime' : undefined}
          onChange={(next) => {
            // Moving the start drags the end with it, keeping the gap.
            const endDate =
              next && draft.date && d.has('ends') ? movedEnd(draft.date, next, draft.endDate) : draft.endDate;
            d.patch({ date: next, endDate, dateTouched: true });
          }}
        />
        {d.has('time') && timeInput('Start time', draft.time, (time) => d.patch({ time }))}
      </div>
      {d.has('ends') && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="micro-label w-[2.875rem] shrink-0">Ends</span>
          <DateField
            className="flex-1 min-w-[8rem]"
            aria-label="End date"
            value={draft.endDate}
            onChange={(endDate) => d.patch({ endDate, dateTouched: true })}
          />
          {d.has('time') && timeInput('End time', draft.endTime, (endTime) => d.patch({ endTime }))}
        </div>
      )}
    </div>
  );
}

function RepeatRow({ d }: { d: DraftApi }) {
  const { firstDayOfWeek } = useApp();
  return (
    <FieldRow label="Repeat" align="start" onRemove={() => d.setOn('repeat', false)}>
      <div className="flex-1">
        <RepeatField
          value={d.draft.repeat}
          onChange={(repeat) => d.patch({ repeat })}
          firstDayOfWeek={firstDayOfWeek}
          date={d.draft.date}
          doable={d.draft.doable}
        />
      </div>
    </FieldRow>
  );
}

function TargetRow({ d }: { d: DraftApi }) {
  const { target, unit } = d.draft;
  const stepper = (label: string, glyph: string, next: number, side: string) => (
    <button
      type="button"
      aria-label={label}
      onClick={() => d.patch({ target: next })}
      className={cn(
        'size-[1.875rem] max-md:size-10 bg-surface border-0 border-line text-ink-secondary text-base cursor-pointer transition-colors hover:bg-subtle hover:text-accent',
        side,
      )}
    >
      {glyph}
    </button>
  );
  return (
    <FieldRow label="Target" onRemove={() => d.setOn('target', false)}>
      <div className="flex items-center border border-line">
        {stepper('Decrease target', '−', Math.max(1, target - 1), 'border-r')}
        <span className="min-w-[4.625rem] text-center text-sm font-medium">
          {target} {target === 1 ? 'time / day' : 'times / day'}
        </span>
        {stepper('Increase target', '+', Math.min(99, target + 1), 'border-l')}
      </div>
      <input
        placeholder="unit (pages, glasses…)"
        aria-label="Unit"
        className="field-input w-32"
        value={unit}
        onChange={(e) => d.patch({ unit: e.target.value })}
      />
      <div className="flex-1" />
    </FieldRow>
  );
}

function RoutineRow({ d }: { d: DraftApi }) {
  return (
    <FieldRow label="Routine" onRemove={() => d.setOn('routine', false)}>
      <Segmented
        aria-label="Routine"
        options={ROUTINE_OPTIONS}
        value={d.draft.routine}
        onChange={(routine) => d.patch({ routine })}
      />
    </FieldRow>
  );
}

function ListRow({ d }: { d: DraftApi }) {
  const { lists, addList } = useApp();
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const create = () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    d.patch({ list: addList({ name: trimmed, sort: nextSort(lists) }).id });
    setAdding(false);
    setName('');
  };
  return (
    <FieldRow label="List" align="start" onRemove={() => d.setOn('list', false)}>
      <div className="flex-1 flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          {[...lists].sort(bySort).map((l) => (
            <button
              key={l.id}
              type="button"
              onClick={() => d.patch({ list: d.draft.list === l.id ? '' : l.id })}
              className="chip"
              data-selected={d.draft.list === l.id || undefined}
            >
              {l.name}
            </button>
          ))}
          <button type="button" onClick={() => setAdding((v) => !v)} className="chip">
            New…
          </button>
        </div>
        {adding && (
          <div className={cn(FIELD_ROW, 'gap-2')}>
            <input
              autoFocus
              placeholder="List name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  create();
                }
              }}
              className="field-input flex-1"
            />
            <Button size="sm" onClick={create} disabled={!name.trim()}>
              Add
            </Button>
          </div>
        )}
      </div>
    </FieldRow>
  );
}

function TagsRow({ d }: { d: DraftApi }) {
  const { tags, addTag } = useApp();
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const [color, setColor] = useState<ColorKey>('blue');
  const [icon, setIcon] = useState(TAG_ICONS[0]);
  const create = () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    const created = addTag({ name: trimmed, color, icon, sort: nextSort(tags), keywords: '' });
    d.patch({ tags: [...d.draft.tags, created.id] });
    setAdding(false);
    setName('');
  };
  return (
    <FieldRow label="Tags" align="start" onRemove={() => d.setOn('tags', false)}>
      <div className="flex-1 flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          {[...tags].sort(bySort).map((t) => {
            const selected = d.draft.tags.includes(t.id);
            return (
              <button
                key={t.id}
                type="button"
                // Toggling on appends: the last tag picked is the one that paints.
                onClick={() =>
                  d.patch({ tags: selected ? d.draft.tags.filter((id) => id !== t.id) : [...d.draft.tags, t.id] })
                }
                className="chip"
                data-selected={selected || undefined}
              >
                <Icon name={t.icon} size="micro" className={COLOR_CLASSES[t.color].text} />
                {t.name}
              </button>
            );
          })}
          <button type="button" onClick={() => setAdding((v) => !v)} className="chip">
            New…
          </button>
        </div>
        {adding && (
          <div className={cn(FIELD_ROW, 'flex-col items-stretch gap-2')}>
            <input
              autoFocus
              placeholder="Tag name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  create();
                }
              }}
              className="field-input"
            />
            <ColorPicker value={color} onChange={(k) => setColor(k ?? DEFAULT_COLOR)} />
            <div className="flex flex-wrap gap-1">
              {TAG_ICONS.map((name) => (
                <button
                  key={name}
                  type="button"
                  title={name}
                  aria-pressed={icon === name}
                  onClick={() => setIcon(name)}
                  className={cn('icon-btn', icon === name && `border-accent ${COLOR_CLASSES[color].text}`)}
                >
                  <Icon name={name} size="base" />
                </button>
              ))}
            </div>
            <Button size="sm" onClick={create} disabled={!name.trim()} className="self-start">
              Add
            </Button>
          </div>
        )}
      </div>
    </FieldRow>
  );
}

function LocationRow({ d }: { d: DraftApi }) {
  return (
    <FieldRow label="Where" onRemove={() => d.setOn('location', false)}>
      <input
        placeholder="Room, address or link"
        value={d.draft.location}
        onChange={(e) => d.patch({ location: e.target.value })}
        className="field-input flex-1"
      />
    </FieldRow>
  );
}

function RemindRow({ d }: { d: DraftApi }) {
  const { reminders } = d.draft;
  const [customOpen, setCustomOpen] = useState(false);
  const [amount, setAmount] = useState('15');
  const [unit, setUnit] = useState<(typeof LEAD_UNITS)[number]['value']>('minutes');
  const toggle = (m: number) => {
    const next = { ...reminders };
    if (next[m]) delete next[m];
    else next[m] = true;
    d.patch({ reminders: next });
  };
  return (
    <FieldRow label="Remind" align="start" onRemove={() => d.setOn('remind', false)}>
      <div className="flex-1 flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          {Array.from(new Set([...REMINDER_QUICK, ...Object.keys(reminders).map(Number)]))
            .sort((a, b) => a - b)
            .map((m) => (
              <button
                key={m}
                type="button"
                onClick={() => toggle(m)}
                className="chip border-solid"
                data-selected={reminders[m] || undefined}
              >
                {reminderLabel(m, 'short')}
              </button>
            ))}
          <button
            type="button"
            onClick={() => setCustomOpen((v) => !v)}
            className="chip"
            data-selected={customOpen || undefined}
          >
            + Custom…
          </button>
        </div>
        {customOpen && (
          <div className="flex items-center gap-2 pt-1 flex-wrap">
            <input
              type="number"
              min="1"
              aria-label="Reminder lead time"
              className="field-input w-16 text-center"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              placeholder="15"
            />
            <Select options={[...LEAD_UNITS]} value={unit} onChange={setUnit} />
            <Button
              size="sm"
              onClick={() => {
                const n = Number.parseInt(amount, 10);
                if (!Number.isFinite(n) || n <= 0) return;
                const mult = LEAD_UNITS.find((u) => u.value === unit)?.mult ?? 1;
                d.patch({ reminders: { ...reminders, [n * mult]: true } });
                setCustomOpen(false);
              }}
            >
              Add
            </Button>
          </div>
        )}
      </div>
    </FieldRow>
  );
}

function NotesRow({ d }: { d: DraftApi }) {
  return (
    <FieldRow label="Notes" align="start" onRemove={() => d.setOn('notes', false)}>
      <textarea
        placeholder="Details, links…"
        rows={3}
        value={d.draft.notes}
        onChange={(e) => d.patch({ notes: e.target.value })}
        className="field-input flex-1 resize-y leading-normal"
      />
    </FieldRow>
  );
}

/** Desktop: every option as a checkbox in the right-hand pane. */
function OptionsAside({ d }: { d: DraftApi }) {
  return (
    <aside className="w-[14rem] shrink-0 border-l border-line px-4 pt-4 pb-4 max-md:hidden">
      <div className="micro-label pb-2">Options</div>
      {d.options.map((o) => (
        <label key={o.key} className="flex cursor-pointer items-center gap-2 py-2 text-sm text-ink">
          <Checkbox checked={d.has(o.key)} onCheckedChange={() => d.toggleField(o.key)} />
          {o.label}
        </label>
      ))}
    </aside>
  );
}

/** Phone: the options not yet on, as `+` chips. */
function PhoneChips({ d }: { d: DraftApi }) {
  return (
    <div className="hidden max-md:flex flex-wrap gap-2">
      {d.options
        .filter((o) => !d.has(o.key))
        .map((o) => (
          <button key={o.key} type="button" onClick={() => d.toggleField(o.key)} className="chip">
            + {o.label}
          </button>
        ))}
    </div>
  );
}

/**
 * The sticky footer band: Cancel and Add/Save, with Delete on an edit. Delete
 * asks inside the footer rather than in a second dialog stacked on this one;
 * a repeating seed is the only case with more than one answer.
 */
function Footer({ d }: { d: DraftApi }) {
  const [confirm, setConfirm] = useState(false);
  const { edit, editDate } = d;
  const recurring = !!edit && edit.repeat.type !== 'none';
  const hasHistory = !!edit && Object.keys(edit.done).length > 0;
  const danger = 'text-danger hover:text-danger';

  return (
    <div className="sticky bottom-0 flex items-center justify-between gap-3 border-t border-line-subtle bg-surface px-4 py-3 max-md:mt-auto">
      {confirm ? (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-ink-muted">
            {recurring ? 'This repeats.' : hasHistory ? 'Delete it and its history?' : 'Delete?'}
          </span>
          {recurring && editDate && edit?.repeat.type === 'every' && (
            <Button variant="ghost" className={danger} onClick={() => d.remove('this')}>
              Just this
            </Button>
          )}
          {recurring && editDate && (
            <Button variant="ghost" className={danger} onClick={() => d.remove('future')}>
              This and future
            </Button>
          )}
          <Button variant="ghost" className={danger} onClick={() => d.remove('all')}>
            {recurring ? 'All' : 'Delete'}
          </Button>
          <Button variant="ghost" onClick={() => setConfirm(false)}>
            Keep
          </Button>
        </div>
      ) : (
        <>
          {edit ? (
            <Button variant="ghost" className={danger} onClick={() => setConfirm(true)}>
              Delete
            </Button>
          ) : (
            <span className="text-xs text-icon-idle max-md:hidden">{d.canSubmit ? 'Enter to save' : ''}</span>
          )}
          <div className="flex items-center gap-2">
            <Button variant="ghost" onClick={d.cancel}>
              Cancel
            </Button>
            <Button onClick={d.submit} disabled={!d.canSubmit}>
              {edit ? 'Save' : 'Add'}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}

/**
 * One optional field: caps label, control, and the "×" that removes it. On
 * the phone the label and the × share the first line and the control wraps
 * onto a full-width second one.
 */
function FieldRow({
  label,
  onRemove,
  align = 'center',
  children,
}: {
  label: string;
  onRemove: () => void;
  /** `start` for a control taller than one line (chips, textarea). */
  align?: 'center' | 'start';
  children: ReactNode;
}) {
  const top = align === 'start';
  return (
    <div className={cn(FIELD_ROW, top && 'items-start', 'max-md:flex-wrap')}>
      <span className={cn('micro-label w-[4.625rem] shrink-0 max-md:order-1 max-md:flex-1', top && 'pt-1')}>
        {label}
      </span>
      {/* `contents` keeps the desktop row flat; on the phone it becomes the full-width second line. */}
      <div
        className={cn(
          'contents max-md:order-3 max-md:flex max-md:basis-full max-md:gap-2',
          top ? 'max-md:items-start' : 'max-md:items-center',
        )}
      >
        {children}
      </div>
      <button
        type="button"
        onClick={onRemove}
        aria-label={`Remove ${label}`}
        className={cn(
          'flex size-[1.375rem] shrink-0 cursor-pointer items-center justify-center border-0 bg-transparent p-0 text-icon-idle transition-colors hover:text-ink max-md:order-2 max-md:size-10',
          top && 'mt-1',
        )}
      >
        <Icon name="close" size="micro" />
      </button>
    </div>
  );
}
