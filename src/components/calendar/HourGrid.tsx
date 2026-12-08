import { type RefObject, useEffect, useRef, useState } from 'react';
import { cn } from '@/lib/utils';
import { COLOR_CLASSES } from '../../colors';
import { useApp } from '../../context/AppContext';
import { fmt } from '../../dates';
import { type Occurrence, shortTime, timeToMinutes } from '../../seedLogic';
import { seedTitle, sharedOpacity, sharedTitleAttr } from '../../sharedLogic';
import { Icon } from '../ui/icon';
import { occDone } from './monthModel';

/**
 * `--day-col`, set on an hour-grid scroller: one day column is an equal share
 * of the scroller's width past the time gutter, for the number of days on
 * screen at once. `100cqw` is the scroller, which is a `@container`; a
 * narrower window shrinks the columns and a longer strip just scrolls.
 */
export const DAY_COL = {
  1: '@container [--day-col:calc(100cqw_-_var(--spacing-gutter-w))]',
  5: '@container [--day-col:calc((100cqw_-_var(--spacing-gutter-w))_/_5)]',
  7: '@container [--day-col:calc((100cqw_-_var(--spacing-gutter-w))_/_7)]',
} as const;

/** `top`/`height` for a point `min` minutes into the day, in hour-grid units. */
function atMinutes(min: number): string {
  return `calc(var(--spacing-hour-h) * ${min / 60})`;
}

interface Positioned {
  occ: Occurrence;
  startMin: number;
  endMin: number;
  lane: number;
  lanes: number;
}

/** Greedy overlap layout: cluster overlapping occurrences, assign lanes within each cluster. */
function layoutDay(occs: Occurrence[]): Positioned[] {
  const items = occs
    .filter((o) => o.seed.time)
    .map((o) => {
      const startMin = timeToMinutes(o.seed.time!);
      const rawEnd = o.seed.endTime ? timeToMinutes(o.seed.endTime) : startMin + 60;
      return { o, startMin, endMin: Math.min(1440, Math.max(rawEnd, startMin + 30)) };
    })
    .sort((a, b) => a.startMin - b.startMin || b.endMin - a.endMin);

  const out: Positioned[] = [];
  let laneEnds: number[] = [];
  let cluster: { item: (typeof items)[number]; lane: number }[] = [];

  const flush = () => {
    const lanes = laneEnds.length;
    for (const { item, lane } of cluster) {
      out.push({ occ: item.o, startMin: item.startMin, endMin: item.endMin, lane, lanes });
    }
    laneEnds = [];
    cluster = [];
  };

  for (const item of items) {
    if (laneEnds.length > 0 && item.startMin >= Math.max(...laneEnds)) flush();
    let lane = laneEnds.findIndex((end) => end <= item.startMin);
    if (lane === -1) {
      lane = laneEnds.length;
      laneEnds.push(0);
    }
    laneEnds[lane] = item.endMin;
    cluster.push({ item, lane });
  }
  flush();
  return out;
}

function hourLabel(h: number): string {
  return shortTime(`${String(h).padStart(2, '0')}:00`);
}

interface Props {
  /** The day columns, YYYY-MM-DD: one (day view), a week, or the phone's strip. */
  days: string[];
  /** Timed single-day occurrences only (bars and chips live in the all-day section). */
  occurrences: Occurrence[];
  /** The ancestor that scrolls this grid (it carries a `DAY_COL` class); opened on 07:00. */
  scrollRef: RefObject<HTMLDivElement | null>;
  onEdit: (o: Occurrence) => void;
  /** The checkbox on a doable block. */
  onToggle: (o: Occurrence) => void;
  onSelectDate?: (dateStr: string) => void;
  /** A click on empty grid: the day and the hour (`HH:00`) under the pointer. */
  onAddAt?: (dateStr: string, time: string) => void;
}

export function HourGrid({ days, occurrences, scrollRef, onEdit, onToggle, onSelectDate, onAddAt }: Props) {
  const { colorOf, iconOf } = useApp();
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // Open on 07:00: the grid is 24 equal hours tall, whatever the font scale.
    // Anything above it in the scroller (the week's header) is sticky, so it
    // covers rather than offsets the first hours.
    const el = ref.current;
    if (el) scrollRef.current?.scrollTo({ top: (el.offsetHeight * 7) / 24 });
  }, [scrollRef]);

  // The current-time line moves on its own, once a minute.
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const id = setInterval(() => setNow(new Date()), 60_000);
    return () => clearInterval(id);
  }, []);
  const todayStr = fmt(now);
  const nowMin = now.getHours() * 60 + now.getMinutes();

  return (
    // The 24-hour body; the parent scrolls it. The gutter sticks to the left
    // edge so the phone's day strip can scroll under it.
    <div ref={ref} className="flex h-[calc(var(--spacing-hour-h)*24)]">
      {/* Time gutter */}
      <div className="flex-shrink-0 sticky left-0 z-20 w-gutter-w bg-surface">
        {Array.from({ length: 23 }, (_, i) => i + 1).map((h) => (
          <span
            key={h}
            className="absolute right-2 text-xs text-ink-muted -translate-y-1/2"
            // dynamic: one label per hour, positioned in grid units
            style={{ top: atMinutes(h * 60) }}
          >
            {hourLabel(h)}
          </span>
        ))}
      </div>

      {/* Day columns */}
      {days.map((dateStr) => {
        const positioned = layoutDay(occurrences.filter((o) => o.startDate === dateStr));
        const isToday = dateStr === todayStr;
        return (
          <div
            key={dateStr}
            className={`w-(--day-col) shrink-0 relative border-l border-line ${isToday ? 'today-cell' : ''}`}
            onClick={(e) => {
              onSelectDate?.(dateStr);
              if (!onAddAt) return;
              const rect = e.currentTarget.getBoundingClientRect();
              const hour = Math.min(23, Math.max(0, Math.floor(((e.clientY - rect.top) / rect.height) * 24)));
              onAddAt(dateStr, `${String(hour).padStart(2, '0')}:00`);
            }}
          >
            {/* hour lines */}
            {Array.from({ length: 23 }, (_, i) => i + 1).map((h) => (
              <div
                key={h}
                className="absolute left-0 right-0 border-t border-line"
                // dynamic: one rule per hour, positioned in grid units
                style={{ top: atMinutes(h * 60) }}
              />
            ))}

            {/* current time line */}
            {isToday && (
              <div
                className="absolute left-0 right-0 z-10 pointer-events-none"
                // dynamic: the current wall-clock minute
                style={{ top: atMinutes(nowMin) }}
              >
                <div className="h-[2px] bg-danger" />
                <div className="w-2 h-2 bg-danger -mt-[0.3125rem] -ml-[0.25rem]" />
              </div>
            )}

            {/* timed blocks: a tint fill, a mark-coloured left rule and text (via `border-current`) */}
            {positioned.map(({ occ, startMin, endMin, lane, lanes }) => {
              const c = COLOR_CLASSES[colorOf(occ.seed)];
              const icon = iconOf(occ.seed);
              const done = !!occ.seed.track && occDone(occ);
              const minutes = endMin - startMin;
              return (
                <div
                  key={occ.key}
                  onClick={(e) => {
                    e.stopPropagation();
                    onEdit(occ);
                  }}
                  title={sharedTitleAttr(occ.seed)}
                  className={cn(
                    'absolute px-xs py-0.5 cursor-pointer overflow-hidden hover:opacity-90 hover:shadow-pop border-l-3 border-current',
                    c.tint,
                    c.text,
                  )}
                  // dynamic: the occurrence's own time span and lane, dimmed when shared
                  style={{
                    top: atMinutes(startMin),
                    height: `calc(${atMinutes(minutes)} - 0.125rem)`,
                    left: `calc(${(lane / lanes) * 100}% + 0.125rem)`,
                    width: `calc(${(1 / lanes) * 100}% - 0.25rem)`,
                    opacity: sharedOpacity(occ.seed),
                  }}
                >
                  <div className="flex items-center gap-1 text-xs font-bold overflow-hidden whitespace-nowrap">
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
                    <span className={cn('min-w-0', done && 'line-through opacity-50')}>{seedTitle(occ.seed)}</span>
                  </div>
                  {minutes >= 45 && (
                    <div className="text-xs opacity-70 overflow-hidden whitespace-nowrap">
                      {shortTime(occ.seed.time!)}
                      {occ.seed.endTime ? ` – ${shortTime(occ.seed.endTime)}` : ''}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}
