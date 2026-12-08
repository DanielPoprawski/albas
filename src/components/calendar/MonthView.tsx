import { useApp } from '../../context/AppContext';
import { fmt } from '../../dates';
import type { Occurrence } from '../../seedLogic';
import { MonthViewDesktop } from './MonthViewDesktop';
import { MonthViewMobile } from './MonthViewMobile';
import { occToggleDate } from './monthModel';
import { useOccurrenceModals } from './useOccurrenceModals';

/**
 * Month grid shell: owns the edit/add modals and the click handlers, and hands
 * them to a layout. The two layouts diverge enough in density and interaction
 * that branching inside one component was the bulk of its complexity.
 */
export function MonthView({ isMobile = false }: { isMobile?: boolean }) {
  const { setSelectedDate, setCalendarMode, toggleDone } = useApp();
  const { open, add, modals } = useOccurrenceModals();

  const layoutProps = {
    onEdit: open,
    onToggle: (o: Occurrence) => toggleDone(o.seed.id, occToggleDate(o, fmt(new Date()))),
    // Clicking a day adds to it, on every device — the phone's day view is a
    // mode in the nav picker, not a tap away from the grid. A cell names a day
    // and no hour, so it starts an all-day seed; the hour grid starts a timed one.
    onDayClick: (dateStr: string) => {
      setSelectedDate(dateStr);
      add({ date: dateStr, allDay: true });
    },
    // "+N more": the day view is where the whole day fits.
    onShowDay: (dateStr: string) => {
      setSelectedDate(dateStr);
      setCalendarMode('day');
    },
  };

  return (
    <>
      {isMobile ? <MonthViewMobile {...layoutProps} /> : <MonthViewDesktop {...layoutProps} />}
      {modals}
    </>
  );
}
