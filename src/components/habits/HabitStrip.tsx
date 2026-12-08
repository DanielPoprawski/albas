import { cn } from '@/lib/utils';
import { useApp } from '../../context/AppContext';
import type { ColorKey, Seed } from '../../types';
import { HabitCell } from './HabitCell';
import { cycleCell, type HistoryCell, weekdayInitial } from './habitModel';

/**
 * A run of day cells for one habit with a weekday initial under each, today's
 * in the accent. Every click goes through `cycleCell`, so a check habit
 * toggles and a count one counts up the same way wherever it is drawn.
 * `cellClass` sizes the cells (`size-*`) and keeps each initial centred over its cell.
 */
export function HabitStrip({
  seed,
  cells,
  color,
  cellClass,
  className,
}: {
  seed: Seed;
  cells: HistoryCell[];
  /** The habit's colour, as `colorOf(seed)`. */
  color: ColorKey;
  cellClass: string;
  /** The wrapper — how the strip sits in its row. */
  className?: string;
}) {
  const { toggleDone, setDone } = useApp();
  return (
    // Individual cells stop propagation; clicking elsewhere in the strip area
    // expands or collapses the habit row as expected.
    <div className={cn('flex flex-col gap-1 max-w-full overflow-x-auto scrollbar-hide', className)}>
      <div
        className="grid grid-flow-col auto-cols-max gap-1"
        role="group"
        aria-label={`${seed.title}, last ${cells.length} days`}
      >
        {cells.map((cell) => (
          <HabitCell
            key={cell.dateStr}
            cell={cell}
            seed={seed}
            color={color}
            className={cn(cellClass, 'enabled:hover:scale-120')}
            onClick={(d) => cycleCell(seed, d, toggleDone, setDone)}
          />
        ))}
      </div>
      <div className="grid grid-flow-col auto-cols-max gap-1" aria-hidden>
        {cells.map((cell) => (
          <span
            key={cell.dateStr}
            className={cn(
              cellClass,
              'flex items-center justify-center text-micro leading-none uppercase',
              cell.today ? 'text-accent font-bold' : 'text-ink-muted',
            )}
          >
            {weekdayInitial(cell.dateStr)}
          </span>
        ))}
      </div>
    </div>
  );
}
