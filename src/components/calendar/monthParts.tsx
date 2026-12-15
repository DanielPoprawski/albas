import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';
import { cn } from '@/lib/utils';
import { COLOR_CLASSES } from '../../colors';
import { useApp } from '../../context/AppContext';
import { type Occurrence, shortTime } from '../../seedLogic';
import { seedTitle, sharedOpacity, sharedTitleAttr } from '../../sharedLogic';
import { Icon } from '../ui/icon';
import { type DayCell, occDone, type WeekRow } from './monthModel';

/** Layout-independent pieces of the month grid, shared by both variants. */

/**
 * What separates the two month layouts inside a cell. Everything else — the
 * span corners, the day number's colour ladder, the span titles, the bar
 * lane spacer, the dimmed chip group and its overflow count — is `MonthCell`.
 */
const CELL_VARIANTS = {
  desktop: {
    cell: 'px-2 py-1',
    liveBg: 'bg-surface',
    dayRow: 'flex items-start justify-between mb-xs',
    dayNumber: 'text-xs font-semibold',
    chips: 'gap-[2px] justify-end text-xs',
    chip: 'text-xs font-semibold px-xs py-[2px] overflow-hidden whitespace-nowrap border hover:shadow-pop',
    /* The time prefix only fits at desktop widths. */
    time: true,
    more: (n: number) => `+${n} more`,
    /* In the chip column, so the overflow count costs a chip's row. */
    moreClass: 'pl-xs',
    moreInline: true,
    /* The spanning bars: `top` clears the day-number row; the ends inset from the cell borders. */
    barTop: 'top-[2.125rem]',
    bar: 'font-bold px-xs',
    barStart: 'ml-1',
    barEnd: 'mr-1',
  },
  mobile: {
    /* No side padding: the chips run border to border for every letter of title. */
    cell: 'pt-0.5 transition-colors hover:bg-accent-tint',
    liveBg: '',
    dayRow: '',
    dayNumber: 'text-xs px-0.5',
    chips: 'gap-px mt-px',
    chip: 'text-xs font-light px-px overflow-hidden whitespace-nowrap hover:opacity-80 hover:shadow-pop',
    time: false,
    more: (n: number) => `+${n}`,
    /* Beside the day number, so the overflow count doesn't cost a chip's line. */
    moreClass: 'absolute top-0.5 right-0.5',
    moreInline: false,
    barTop: 'top-5',
    bar: 'font-normal px-0.5',
    barStart: 'ml-px',
    barEnd: 'mr-px',
  },
} as const;

export type MonthCellVariant = keyof typeof CELL_VARIANTS;

/**
 * How many chips a cell can show, measured rather than fixed: the chip column
 * takes whatever the day number, span titles and bar lanes leave, which
 * differs per week and with the window. `rows` is null until a chip has been
 * measured, so a cell starts by drawing one chip to size by; the chip height
 * is kept so a cell with no room (and so no chip) can still re-measure.
 * `moreInline` reserves a row for the overflow count when it sits in the column.
 */
function useChipCapacity(total: number, moreInline: boolean) {
  const ref = useRef<HTMLDivElement>(null);
  const chipH = useRef(0);
  const [rows, setRows] = useState<number | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || total === 0) return;
    const measure = () => {
      const chip = el.querySelector<HTMLElement>('[data-chip]');
      if (chip) chipH.current = chip.offsetHeight;
      if (!chipH.current) return;
      const gap = Number.parseFloat(getComputedStyle(el).rowGap) || 0;
      setRows(Math.floor((el.clientHeight + gap) / (chipH.current + gap)));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [total]);

  const shown = rows === null ? Math.min(total, 1) : total <= rows ? total : Math.max(rows - (moreInline ? 1 : 0), 0);
  return { ref, shown };
}

/** Shared inline content for an occurrence pill/chip/block: checkbox, icon, optional time, and title. */
export function OccurrenceBody({
  occ,
  done,
  showTime,
  onToggle,
  titleClassName,
}: {
  occ: Occurrence;
  done: boolean;
  showTime?: boolean;
  onToggle: (o: Occurrence) => void;
  titleClassName?: string;
}) {
  const { iconOf } = useApp();
  const icon = iconOf(occ.seed);
  return (
    <>
      {occ.seed.track && !occ.seed.sharedBy && (
        <Icon
          name={done ? 'check_box' : 'check_box_outline_blank'}
          size="micro"
          className="cursor-pointer"
          onClick={(e) => {
            e.stopPropagation();
            onToggle(occ);
          }}
        />
      )}
      {icon && <Icon name={icon} size="micro" />}
      {/* IMPORTANT: Never truncate the titles */}
      <span className={cn('min-w-0', titleClassName)}>
        {showTime && occ.seed.time && <span className="font-normal opacity-70">{shortTime(occ.seed.time)} </span>}
        {seedTitle(occ.seed)}
      </span>
    </>
  );
}

/** Shared spanning bar rendering for `BarsOverlay` and `WeekView`'s `AllDaySection`. */
export function SpanBars({
  lanes,
  rowOffset = 0,
  barClassName,
  startClassName,
  endClassName,
  dimAt,
  onEdit,
}: {
  lanes: { seg: WeekRow['barLanes'][number]['seg']; lane: number }[];
  rowOffset?: number;
  barClassName?: string;
  startClassName?: string;
  endClassName?: string;
  dimAt?: (seg: WeekRow['barLanes'][number]['seg']) => number;
  onEdit: (o: Occurrence) => void;
}) {
  const { colorOf, iconOf } = useApp();
  return (
    <>
      {lanes.map(({ seg, lane }) => {
        const icon = seg.startsHere ? iconOf(seg.item.seed) : null;
        const opacity = (sharedOpacity(seg.item.seed) ?? 1) * (dimAt ? dimAt(seg) : 1);
        return (
          <div
            key={seg.item.key}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(seg.item);
            }}
            title={sharedTitleAttr(seg.item.seed)}
            className={cn(
              'cursor-pointer flex items-center gap-1 text-xs overflow-hidden whitespace-nowrap hover:opacity-90 hover:shadow-pop h-lane-h leading-(--spacing-lane-h) mb-0.5 text-on-accent',
              barClassName,
              COLOR_CLASSES[colorOf(seg.item.seed)].bg,
              seg.startsHere && startClassName,
              seg.endsHere && endClassName,
            )}
            // dynamic: grid placement, dimmed when shared or elapsed
            style={{
              gridColumn: `${seg.startCol} / span ${seg.span}`,
              gridRow: rowOffset + lane + 1,
              opacity: opacity === 1 ? undefined : opacity,
            }}
          >
            {icon && <Icon name={icon} size="micro" />}
            {seg.startsHere ? seedTitle(seg.item.seed) : '…'}
          </div>
        );
      })}
    </>
  );
}

/** One day of the month grid: the cell body both layouts draw. */
export function MonthCell({
  cell,
  week,
  variant,
  className,
  onDayClick,
  onShowDay,
  onEdit,
  onToggle,
}: {
  cell: DayCell;
  week: WeekRow;
  variant: MonthCellVariant;
  /** Borders and any layout-specific extras (the phone's selected tint). */
  className?: string;
  onDayClick: (dateStr: string) => void;
  onShowDay: (dateStr: string) => void;
  onEdit: (o: Occurrence) => void;
  onToggle: (o: Occurrence) => void;
}) {
  const { colorOf } = useApp();
  const v = CELL_VARIANTS[variant];
  const dim = dimCell(cell);
  const { ref: chipsRef, shown } = useChipCapacity(cell.pills.length, v.moreInline);
  const hidden = cell.pills.length - shown;

  const chip = (o: Occurrence): ReactNode => {
    const c = COLOR_CLASSES[colorOf(o.seed)];
    const done = !!o.seed.track && occDone(o);
    return (
      <div
        key={o.key}
        data-chip=""
        onClick={(e) => {
          e.stopPropagation();
          onEdit(o);
        }}
        title={sharedTitleAttr(o.seed)}
        className={cn(
          v.chip,
          c.tint,
          c.line,
          c.ink,
          'flex items-center gap-1',
          o.seed.sharedBy && 'opacity-45',
          done && 'line-through opacity-50',
        )}
      >
        <OccurrenceBody occ={o} done={done} showTime={v.time} onToggle={onToggle} />
      </div>
    );
  };

  return (
    <div
      className={cn(
        'relative flex flex-col cursor-pointer overflow-hidden',
        v.cell,
        cell.isCurrentMonth ? (cell.isPast ? 'bg-past-cell' : v.liveBg) : 'bg-outside-cell',
        // a long span washes its cells in its own tint
        cell.wash && COLOR_CLASSES[cell.wash].tint,
        cell.isToday && 'today-cell',
        className,
      )}
      onClick={() => onDayClick(cell.dateStr)}
    >
      <SpanCorners cell={cell} />

      <div className={v.dayRow}>
        <span
          className={cn(
            v.dayNumber,
            cell.isCurrentMonth
              ? cell.isPast
                ? 'text-past-ink'
                : cell.isWeekend
                  ? 'font-bold text-ink'
                  : 'text-ink-secondary'
              : 'text-outside-ink',
          )}
        >
          {cell.date.getDate()}
        </span>
      </div>

      {/* space reserved for the spanning bars overlay (positioned right below the day row) */}
      {week.barLaneCount > 0 && (
        // dynamic: one lane-row per bar lane this week carries
        <div style={{ height: `calc(var(--spacing-lane-row) * ${week.barLaneCount})` }} />
      )}

      <SpanTitles cell={cell} onEdit={onEdit} />

      {/* Chips, as many as the rest of the cell fits (`useChipCapacity`
          measures this column). Past/outside days dull their chips as one
          group rather than each chip computing its own dim — the wrapper isn't
          absolutely positioned, so opacity here doesn't disturb the overlay
          layers (BarsOverlay/SpanCorners) painted outside it. */}
      <div ref={chipsRef} className={cn('flex flex-1 min-h-0 flex-col overflow-hidden', v.chips, dim && 'opacity-50')}>
        {cell.pills.slice(0, shown).map(chip)}
        {hidden > 0 && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onShowDay(cell.dateStr);
            }}
            className={cn(
              'cursor-pointer text-left text-xs text-ink-muted hover:text-ink hover:underline',
              v.moreClass,
            )}
          >
            {v.more(hidden)}
          </button>
        )}
      </div>
    </div>
  );
}

/**
 * Whether a cell's own content (chips, titles, bars) should read as
 * dulled: an elapsed day in the current month, or any day outside it. Kept
 * separate from the cell *background* choice (outside beats past there) since
 * both cases dim the same way.
 */
export function dimCell(cell: DayCell): boolean {
  return cell.isPast || !cell.isCurrentMonth;
}

/** Half-border brackets marking the start/end days of a multi-day span, drawn in its colour via `border-current`. */
export function SpanCorners({ cell }: { cell: DayCell }) {
  const { colorOf } = useApp();
  return (
    <>
      {cell.longStarts.map((o) => (
        <span key={`s-${o.key}`} className={cn('pointer-events-none', COLOR_CLASSES[colorOf(o.seed)].text)}>
          <span className="absolute top-0 left-0 w-2 h-2 border-t-2 border-l-2 border-current" />
          <span className="absolute bottom-0 left-0 w-2 h-2 border-b-2 border-l-2 border-current" />
        </span>
      ))}
      {cell.longEnds.map((o) => (
        <span key={`e-${o.key}`} className={cn('pointer-events-none', COLOR_CLASSES[colorOf(o.seed)].text)}>
          <span className="absolute top-0 right-0 w-2 h-2 border-t-2 border-r-2 border-current" />
          <span className="absolute bottom-0 right-0 w-2 h-2 border-b-2 border-r-2 border-current" />
        </span>
      ))}
    </>
  );
}

/** The span's name, shown once on its start day. */
export function SpanTitles({ cell, onEdit }: { cell: DayCell; onEdit: (o: Occurrence) => void }) {
  const { colorOf, iconOf } = useApp();
  // Multiplied rather than a separate `opacity-50` class: an inline `style`
  // always wins over a class, so a shared seed's own opacity would silently
  // swallow the dim.
  const dimFactor = dimCell(cell) ? 0.5 : 1;
  return (
    <>
      {cell.longStarts.map((o) => {
        const icon = iconOf(o.seed);
        return (
          <div
            key={`t-${o.key}`}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(o);
            }}
            title={sharedTitleAttr(o.seed)}
            className={cn(
              'flex items-center gap-1 text-xs font-bold uppercase tracking-wide overflow-hidden whitespace-nowrap hover:opacity-70 hover:shadow-pop',
              COLOR_CLASSES[colorOf(o.seed)].text,
            )}
            // dynamic: dimmed when shared or elapsed
            style={{ opacity: (sharedOpacity(o.seed) ?? 1) * dimFactor }}
          >
            {icon && <Icon name={icon} size="micro" />}
            {seedTitle(o.seed)}
          </div>
        );
      })}
    </>
  );
}

/**
 * All-day bars, absolutely positioned over the week's cells.
 * `variant` places them below the day-number row, which is shorter on the
 * phone, and sets their weight.
 *
 * Bars span multiple columns, so a single segment can straddle both dimmed
 * and live days — splitting one visually would look broken, so a segment
 * only dulls when *every* column it covers is dimmed (`week.days`, in
 * column order); a bar still running into today or the future stays at full
 * strength.
 */
export function BarsOverlay({
  week,
  variant,
  onEdit,
}: {
  week: WeekRow;
  variant: MonthCellVariant;
  onEdit: (o: Occurrence) => void;
}) {
  const v = CELL_VARIANTS[variant];
  if (week.barLanes.length === 0) return null;
  return (
    <div className={cn('absolute left-0 right-0 grid grid-cols-7 auto-rows-min pointer-events-none', v.barTop)}>
      <SpanBars
        lanes={week.barLanes}
        barClassName={cn('pointer-events-auto', v.bar)}
        startClassName={v.barStart}
        endClassName={v.barEnd}
        dimAt={(seg) => (week.days.slice(seg.startCol - 1, seg.startCol - 1 + seg.span).every(dimCell) ? 0.5 : 1)}
        onEdit={onEdit}
      />
    </div>
  );
}
