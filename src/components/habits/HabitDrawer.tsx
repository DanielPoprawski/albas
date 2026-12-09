import { useApp } from '../../context/AppContext';
import { InlineEditor } from '../InlineEditor';
import { Icon } from '../ui/icon';
import { HabitCell } from './HabitCell';
import { cycleCell, type HabitData, HISTORY_WEEKS, monthLabels } from './habitModel';

/**
 * The panel under an open habit row: the full 16-week heatmap with month
 * labels, the streaks and rates, the reminder, above the inline editor whose
 * "Advanced…" is the way into the full modal. Left-inset so the grid lines up
 * under the row's name.
 */
export function HabitDrawer({ habit, onEdit }: { habit: HabitData; onEdit: () => void }) {
  const { toggleDone, setDone, colorOf } = useApp();
  const { seed } = habit;
  const color = colorOf(seed);
  const labels = monthLabels(habit.cells, HISTORY_WEEKS);

  const reminder = seed.reminders.length > 0 ? (seed.time ? `At ${seed.time}` : 'On due days') : 'Off';

  return (
    <div className="flex flex-col gap-4 pl-[3.375rem] pr-3 pt-4 pb-4 bg-surface-hover max-md:pl-3">
      <InlineEditor seed={seed} onAdvanced={onEdit} />
      <div className="flex items-start gap-6 max-md:flex-col">
        <div className="flex flex-col gap-2 overflow-x-auto scrollbar-hide max-w-full">
          <div
            className="grid grid-flow-col gap-1 justify-start"
            aria-hidden
            // dynamic: one column per week of history, aligned with the heatmap below
            style={{ gridTemplateColumns: `repeat(${HISTORY_WEEKS}, 0.6875rem)` }}
          >
            {labels.map((label, i) => (
              <span
                key={habit.cells[i * 7].dateStr}
                className="whitespace-nowrap overflow-visible text-micro leading-none uppercase tracking-wider text-ink-muted"
              >
                {label}
              </span>
            ))}
          </div>
          <div
            className="grid grid-flow-col grid-rows-[repeat(7,0.6875rem)] gap-1 justify-start"
            role="group"
            aria-label={`${seed.title}, last ${HISTORY_WEEKS} weeks`}
            // dynamic: one column per week of history
            style={{ gridTemplateColumns: `repeat(${HISTORY_WEEKS}, 0.6875rem)` }}
          >
            {habit.cells.map((cell) => (
              <HabitCell
                key={cell.dateStr}
                cell={cell}
                seed={seed}
                color={color}
                className="size-[0.6875rem] enabled:hover:scale-125"
                onClick={(d) => cycleCell(seed, d, toggleDone, setDone)}
              />
            ))}
          </div>
        </div>

        <div className="flex flex-col gap-3 pt-4 max-md:pt-0">
          <div className="flex gap-4">
            {[
              ['Streak', habit.currentStreak],
              ['Best', habit.bestStreak],
              ['Week', `${habit.weeklyRate}%`],
              [`${HISTORY_WEEKS} weeks`, `${habit.completion}%`],
            ].map(([label, value]) => (
              <div key={label} className="flex flex-col">
                <span className="font-heading text-base font-bold leading-[1.1] text-ink tabular-nums">{value}</span>
                <span className="text-micro text-ink-muted whitespace-nowrap">{label}</span>
              </div>
            ))}
          </div>
          <span className="flex items-center gap-2 text-xs text-ink-secondary">
            <Icon name="notifications" size="micro" />
            Reminder · {reminder}
          </span>
        </div>
      </div>
    </div>
  );
}
