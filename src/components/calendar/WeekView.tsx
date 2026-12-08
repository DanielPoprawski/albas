import { useMemo } from 'react';
import { cn } from '@/lib/utils';
import { syncMonth } from '../../calendarNav';
import { COLOR_CLASSES } from '../../colors';
import { useApp } from '../../context/AppContext';
import { addDays, diffDays, fmt, parse, WEEKDAYS, weekOf } from '../../dates';
import { expandSeeds, type Occurrence } from '../../seedLogic';
import { seedTitle, sharedOpacity, sharedTitleAttr } from '../../sharedLogic';
import { Icon } from '../ui/icon';
import { DAY_COL, HourGrid } from './HourGrid';
import { assignLanes, gridSeeds, laneCount, occDone, occKind, occToggleDate, weekSegments } from './monthModel';
import { useOccurrenceModals } from './useOccurrenceModals';
import { useSnapStrip } from './useSnapStrip';

/** Days a strip renders around the anchor, and when a settled scroll shifts the window. */
const WINDOW = 35;
const CENTER = 15;
const RECENTER = 5;
/** Day indices count from here, so the strip can be addressed by integer. */
const EPOCH = '2000-01-01';
const dayAt = (index: number) => addDays(EPOCH, index);

/**
 * The hour grid for `visible` days at once. 7 is the anchor's week, fixed;
 * 5 (the phone) and 1 (day view) are a strip of days scrolling on in both
 * directions with the selected date at the left edge — stepping, "today" and
 * search land it there, and settling a scroll selects whatever came to rest.
 * Only the single day has room for habits.
 */
export function WeekView({ visible }: { visible: 1 | 5 | 7 }) {
  const { selectedDate, setSelectedDate, setCurrentMonth, allSeeds, firstDayOfWeek, isVisible, toggleDone } = useApp();
  const { open, add, modals } = useOccurrenceModals();

  const todayStr = fmt(new Date());
  const anchor = selectedDate ?? todayStr;
  const strip = visible < 7;
  const { start, scrollRef, onScroll } = useSnapStrip(diffDays(EPOCH, anchor), {
    enabled: strip,
    size: WINDOW,
    center: CENTER,
    recenter: RECENTER,
    visible,
    itemWidth: (el) => el.querySelector('[data-day]')?.getBoundingClientRect().width ?? 0,
    onSettle: (index) => {
      setSelectedDate(dayAt(index));
      syncMonth({ setCurrentMonth, setSelectedDate }, dayAt(index));
    },
  });
  const days = strip
    ? Array.from({ length: WINDOW }, (_, i) => dayAt(start + i))
    : weekOf(parse(anchor), firstDayOfWeek);
  const first = days[0];
  const last = days[days.length - 1];

  const occurrences = useMemo(() => {
    const seeds =
      visible === 1 ? allSeeds.filter((s) => s.date !== null && isVisible(s)) : gridSeeds(allSeeds, isVisible);
    return expandSeeds(seeds, first, last, firstDayOfWeek);
  }, [allSeeds, isVisible, first, last, firstDayOfWeek, visible]);

  return (
    <div className="flex-1 min-h-0 border overflow-hidden shadow-modal flex flex-col border-line bg-surface">
      {/* One scroller for both axes: the header and all-day rows stick to its
          top, the time gutters to its left, so a strip can scroll sideways
          (snapping to a day) while the hours scroll down. */}
      <div
        ref={scrollRef}
        onScroll={onScroll}
        className={cn(
          'relative flex-1 min-h-0 overflow-auto scrollbar-hide',
          DAY_COL[visible],
          strip && 'snap-x snap-mandatory scroll-pl-gutter-w',
        )}
      >
        {/* The track is as wide as its day columns — exactly the scroller on desktop. */}
        <div className="w-max">
          <div className="sticky top-0 z-30 bg-surface">
            <DayHeaders days={days} today={todayStr} />
            <AllDaySection days={days} occurrences={occurrences} today={todayStr} onOpen={open} />
          </div>

          <HourGrid
            days={days}
            occurrences={occurrences.filter((o) => occKind(o) === 'timed')}
            scrollRef={scrollRef}
            onEdit={open}
            onToggle={(o) => toggleDone(o.seed.id, occToggleDate(o, todayStr))}
            // On a strip the selected day is the left edge, and a tap that
            // opens the add modal shouldn't also scroll the strip.
            onSelectDate={strip ? undefined : setSelectedDate}
            onAddAt={(date, time) => add({ date, time })}
          />
        </div>
      </div>

      {modals}
    </div>
  );
}

/** Weekday + date per column; the date in the accent when today, tinted when selected. */
function DayHeaders({ days, today }: { days: string[]; today: string }) {
  const { selectedDate, setSelectedDate } = useApp();
  return (
    <div className="flex border-b border-line bg-subtle">
      <div className="flex-shrink-0 sticky left-0 z-20 w-gutter-w bg-subtle" />
      {days.map((dateStr) => {
        const dayNum = parse(dateStr).getDay();
        return (
          <button
            type="button"
            key={dateStr}
            data-day
            onClick={() => setSelectedDate(dateStr)}
            className={cn(
              'w-(--day-col) shrink-0 snap-start py-sm flex flex-col items-center gap-0.5 cursor-pointer',
              dateStr < today && 'bg-past-cell',
              dateStr === today && 'today-cell',
            )}
          >
            <span
              className={cn(
                'text-xs font-bold tracking-wider',
                dayNum === 0 || dayNum === 6 ? 'text-ink' : 'text-ink-muted',
              )}
            >
              {WEEKDAYS[dayNum].toUpperCase()}
            </span>
            <span
              className={cn(
                'w-7 h-7 flex items-center justify-center text-sm font-bold',
                dateStr === today
                  ? 'bg-accent text-on-accent shadow-pop'
                  : dateStr === selectedDate
                    ? 'bg-accent/15 text-accent'
                    : 'text-ink-secondary',
              )}
            >
              {parse(dateStr).getDate()}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** Under the headers: thin multi-day lanes, all-day bars, then one row of to-do chips per day. */
function AllDaySection({
  days,
  occurrences,
  today,
  onOpen,
}: {
  days: string[];
  occurrences: Occurrence[];
  today: string;
  onOpen: (o: Occurrence) => void;
}) {
  const { colorOf, iconOf, toggleDone } = useApp();
  const longLanes = assignLanes(
    weekSegments(
      occurrences.filter((o) => occKind(o) === 'long'),
      days,
    ),
  );
  const barLanes = assignLanes(
    weekSegments(
      occurrences.filter((o) => occKind(o) === 'bar'),
      days,
    ),
  );
  const chips = occurrences.filter((o) => occKind(o) === 'chip');
  const nLongLanes = laneCount(longLanes);
  // to-do chips sit in the single grid row below every bar lane
  const chipRow = nLongLanes + laneCount(barLanes) + 1;
  if (longLanes.length === 0 && barLanes.length === 0 && chips.length === 0) return null;

  return (
    <div className="flex border-b border-line">
      <div className="flex-shrink-0 sticky left-0 z-20 w-gutter-w bg-surface flex items-start justify-end pr-2 pt-1">
        <span className="text-xs text-ink-muted uppercase">all day</span>
      </div>
      <div
        className="grid auto-rows-min py-1"
        // dynamic: one track per rendered day
        style={{ gridTemplateColumns: `repeat(${days.length}, var(--day-col))` }}
      >
        {longLanes.map(({ seg, lane }) => (
          <div
            key={`l-${seg.item.key}`}
            title={sharedTitleAttr(seg.item.seed) ?? seg.item.seed.title}
            onClick={() => onOpen(seg.item)}
            className={cn(
              'cursor-pointer h-[0.3125rem] mb-0.5 opacity-65',
              COLOR_CLASSES[colorOf(seg.item.seed)].bg,
              seg.startsHere && 'ml-2',
              seg.endsHere && 'mr-2',
            )}
            // dynamic: grid placement
            style={{ gridColumn: `${seg.startCol} / span ${seg.span}`, gridRow: lane + 1 }}
          />
        ))}
        {barLanes.map(({ seg, lane }) => {
          const icon = seg.startsHere ? iconOf(seg.item.seed) : null;
          return (
            <div
              key={seg.item.key}
              onClick={() => onOpen(seg.item)}
              title={sharedTitleAttr(seg.item.seed)}
              className={cn(
                'cursor-pointer flex items-center gap-1 text-xs font-bold px-xs overflow-hidden whitespace-nowrap hover:opacity-90 hover:shadow-pop h-lane-h leading-(--spacing-lane-h) mb-0.5 text-on-accent',
                COLOR_CLASSES[colorOf(seg.item.seed)].bg,
                seg.startsHere && 'ml-1',
                seg.endsHere && 'mr-1',
              )}
              // dynamic: grid placement, dimmed when shared
              style={{
                gridColumn: `${seg.startCol} / span ${seg.span}`,
                gridRow: nLongLanes + lane + 1,
                opacity: sharedOpacity(seg.item.seed),
              }}
            >
              {icon && <Icon name={icon} size="micro" />}
              {seg.startsHere ? seedTitle(seg.item.seed) : '…'}
            </div>
          );
        })}
        {days.map((dateStr, i) => {
          const dayChips = chips.filter((o) => o.startDate === dateStr);
          if (dayChips.length === 0) return null;
          return (
            <div
              key={dateStr}
              className="flex flex-col gap-0.5 px-0.5"
              // dynamic: grid placement of the day column
              style={{ gridColumn: `${i + 1} / span 1`, gridRow: chipRow }}
            >
              {dayChips.slice(0, 3).map((o) => {
                const c = COLOR_CLASSES[colorOf(o.seed)];
                const icon = iconOf(o.seed);
                const done = occDone(o);
                return (
                  <div
                    key={o.key}
                    onClick={() => onOpen(o)}
                    title={sharedTitleAttr(o.seed)}
                    className={cn(
                      'flex items-center gap-1 cursor-pointer text-xs font-bold px-xs py-0.5 overflow-hidden whitespace-nowrap hover:opacity-80 hover:shadow-pop border-l-3 border-current',
                      c.tint,
                      c.text,
                      done && 'line-through opacity-50',
                    )}
                    // dynamic: dimmed when shared
                    style={{ opacity: sharedOpacity(o.seed) }}
                  >
                    {!o.seed.sharedBy && (
                      <Icon
                        name={done ? 'check_box' : 'check_box_outline_blank'}
                        size="micro"
                        onClick={(e) => {
                          e.stopPropagation();
                          toggleDone(o.seed.id, occToggleDate(o, today));
                        }}
                      />
                    )}
                    {icon && <Icon name={icon} size="micro" />}
                    {/* IMPORTANT: Never truncate seed title */}
                    <span className="min-w-0">{seedTitle(o.seed)}</span>
                  </div>
                );
              })}
              {dayChips.length > 3 && <div className="text-xs text-ink-muted pl-xs">+{dayChips.length - 3} more</div>}
            </div>
          );
        })}
      </div>
    </div>
  );
}
