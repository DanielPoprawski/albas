import { useState } from 'react';
import { cn } from '@/lib/utils';
import { MOBILE_WEEK_DAYS } from '../calendarNav';
import { useApp } from '../context/AppContext';
import { addDays, fmt, parse, shortDate } from '../dates';
import { AddModal } from './AddModal';
import { CalendarNav } from './calendar/CalendarNav';
import { MonthView } from './calendar/MonthView';
import { WeekView } from './calendar/WeekView';
import { ListsView } from './ListsView';
import { SearchPalette } from './search/SearchPalette';
import { Icon } from './ui/icon';

type Tab = 'calendar' | 'lists';

/**
 * The phone: a top bar, the calendar or the lists, a + button and the two
 * tabs. `AppShell` mounts it only under the phone breakpoint; the desktop
 * has the month view with `RightPanel` beside it instead.
 */
export function HomeView() {
  const { calendarMode, currentMonth, selectedDate, setActiveView } = useApp();
  const [tab, setTab] = useState<Tab>('calendar');
  const [adding, setAdding] = useState(false);
  const anchor = selectedDate ?? fmt(new Date());

  let title = 'Lists';
  if (tab === 'calendar') {
    if (calendarMode === 'month')
      title = currentMonth.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
    // the strip's left edge and the days on screen beside it
    else if (calendarMode === 'week')
      title = `${shortDate(anchor)} – ${shortDate(addDays(anchor, MOBILE_WEEK_DAYS - 1))}`;
    else title = parse(anchor).toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' });
  }

  return (
    <div className="flex h-full w-full flex-col bg-page">
      {/* Top bar: [calendar view] [date / tab name] [search, settings]. Both
          sides are two buttons wide so the title stays centred. */}
      <div className="flex items-center justify-between p-2 text-center font-heading text-sm font-bold text-ink">
        <div className="flex flex-1 justify-start">{tab === 'calendar' && <CalendarNav compact />}</div>
        <div className="shrink-0">{title}</div>
        <div className="flex flex-1 justify-end gap-2">
          <SearchPalette
            scope={tab}
            compact
            className="icon-btn size-8 border-0 bg-subtle text-ink-muted active:bg-line"
          />
          {/* The only route to Settings on a phone: the sidebar and bottom bar are `max-md:hidden`. */}
          <button
            type="button"
            className="icon-btn size-8 border-0 bg-subtle text-ink-muted active:bg-line"
            title="Settings"
            onClick={() => setActiveView('settings')}
          >
            <Icon name="settings" size="base" />
          </button>
        </div>
      </div>

      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
        {tab === 'calendar' ? (
          <div className="flex min-h-0 flex-1 flex-col bg-surface">
            {calendarMode === 'month' && <MonthView isMobile />}
            {calendarMode === 'week' && <WeekView visible={MOBILE_WEEK_DAYS} />}
            {calendarMode === 'day' && <WeekView visible={1} />}
          </div>
        ) : (
          <ListsView />
        )}
      </div>

      {/* Adding on the Lists tab; the calendar adds by tapping a day. */}
      {tab === 'lists' && (
        <button
          type="button"
          title="New to-do"
          onClick={() => setAdding(true)}
          className="fixed right-4 bottom-19 z-20 flex size-12 cursor-pointer items-center justify-center border-0 bg-accent text-on-accent shadow-pop active:bg-accent-hover"
        >
          <Icon name="add" size="primary" />
        </button>
      )}

      <div className="flex h-15 shrink-0 items-center justify-around gap-2 border-t border-line bg-surface">
        <TabButton tab="calendar" current={tab} onPick={setTab} icon="calendar_month" label="Calendar" />
        <TabButton tab="lists" current={tab} onPick={setTab} icon="checklist" label="Lists" />
      </div>

      {/* A to-do starts undated, as the old quick-add did. */}
      {adding && <AddModal defaultDoable defaultDate="" onClose={() => setAdding(false)} />}
    </div>
  );
}

function TabButton({
  tab,
  current,
  onPick,
  icon,
  label,
}: {
  tab: Tab;
  current: Tab;
  onPick: (tab: Tab) => void;
  icon: string;
  label: string;
}) {
  return (
    <button
      type="button"
      className={cn(
        'flex min-h-11 flex-1 cursor-pointer flex-col items-center justify-center gap-1 border-0 bg-transparent p-2 text-xs font-semibold uppercase tracking-[0.04em] text-ink-muted transition-all active:bg-subtle',
        current === tab && 'text-accent',
      )}
      onClick={() => onPick(tab)}
      title={label}
    >
      <Icon name={icon} size="primary" />
      <span>{label}</span>
    </button>
  );
}
