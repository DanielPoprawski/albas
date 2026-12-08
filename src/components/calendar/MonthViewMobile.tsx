import { cn } from '@/lib/utils';
import { useApp } from '../../context/AppContext';
import { rotateWeek, WEEKDAYS } from '../../dates';
import { type MonthLayoutProps, useMonthModel } from './monthModel';
import { BarsOverlay, MonthCell } from './monthParts';
import { useSnapStrip } from './useSnapStrip';

/**
 * At least five rows. A month's natural 4–6 rows means the row height changes
 * as you swipe, which reads as the grid resizing under your thumb. The floor
 * costs a four-week February a strip of greyed next-month days and buys a
 * grid that holds still; a six-week month still gets its sixth row, a little
 * shorter, since the grid's height is fixed and each cell shows what fits.
 */
const MIN_WEEKS = 5;

const monthIndex = (m: Date) => m.getFullYear() * 12 + m.getMonth();
const monthAt = (index: number) => new Date(Math.floor(index / 12), index % 12, 1);

/**
 * The phone's month: three month panels on a strip that snaps a panel at a
 * time, the viewed month in the middle — a swipe either way settles on its
 * neighbour and the strip re-centres under it. Stepping from the top bar or
 * "jump to today" scrolls the same strip.
 */
export function MonthViewMobile(props: MonthLayoutProps) {
  const { firstDayOfWeek, currentMonth, setCurrentMonth } = useApp();
  const { start, scrollRef, onScroll } = useSnapStrip(monthIndex(currentMonth), {
    enabled: true,
    size: 3,
    center: 1,
    recenter: 1,
    visible: 1,
    itemWidth: (el) => el.clientWidth,
    onSettle: (index) => setCurrentMonth(monthAt(index)),
  });

  return (
    // full bleed — the grid meets both screen edges, so no rounding or border;
    // condensed type fits more of each title in a narrow column
    <div className="condensed flex-1 min-h-0 flex flex-col bg-surface">
      {/* Weekday headers, outside the strip: identical every month. */}
      <div className="grid grid-cols-7 border-b border-line bg-subtle">
        {rotateWeek(WEEKDAYS, firstDayOfWeek).map((day, i) => (
          <div key={i} className="text-center text-xs font-bold text-ink-muted">
            {day[0]}
          </div>
        ))}
      </div>

      <div
        ref={scrollRef}
        onScroll={onScroll}
        className="flex flex-1 min-h-0 overflow-x-auto overflow-y-hidden snap-x snap-mandatory scrollbar-hide"
      >
        {[0, 1, 2].map((i) => (
          <MonthPanel key={start + i} month={monthAt(start + i)} {...props} />
        ))}
      </div>
    </div>
  );
}

/** One month's week rows, a full strip width wide. */
function MonthPanel({ month, onEdit, onToggle, onDayClick, onShowDay }: { month: Date } & MonthLayoutProps) {
  const weeks = useMonthModel(month, MIN_WEEKS);
  return (
    <div className="flex w-full shrink-0 snap-start flex-col">
      {weeks.map((week) => (
        // Equal rows sharing the dashboard's fixed calendar height
        // (`HomeView`), never sized by content: `flex-1 min-h-0` on the row
        // and `grid-rows-1` on its track mean a busy week clips and counts
        // the chips that don't fit instead of growing past a quiet one.
        <div key={week.key} className="relative min-h-0 flex-1 grid grid-cols-7 grid-rows-1">
          {week.days.map((cell) => (
            <MonthCell
              key={cell.dateStr}
              cell={cell}
              week={week}
              variant="mobile"
              className={cn(
                'border-r border-b border-line',
                cell.isSelected && !cell.isToday && !cell.wash && 'bg-accent/10',
              )}
              onDayClick={onDayClick}
              onShowDay={onShowDay}
              onEdit={onEdit}
              onToggle={onToggle}
            />
          ))}

          <BarsOverlay week={week} variant="mobile" onEdit={onEdit} />
        </div>
      ))}
    </div>
  );
}
