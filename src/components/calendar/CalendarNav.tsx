import { useState } from 'react';
import { goToday as navToday, syncMonth } from '../../calendarNav';
import { useApp } from '../../context/AppContext';
import { fmt } from '../../dates';
import type { CalendarMode } from '../../types';
import { Dialog, DialogContent, DialogTitle } from '../ui/dialog';
import { Icon } from '../ui/icon';

const MODES: { value: CalendarMode; label: string; icon: string; hint: string }[] = [
  { value: 'month', label: 'Month', icon: 'calendar_view_month', hint: 'The whole month at a glance' },
  { value: 'week', label: 'Week', icon: 'calendar_view_week', hint: 'Seven days, hour by hour' },
  { value: 'day', label: 'Day', icon: 'calendar_view_day', hint: 'One day, hour by hour' },
];

/** The phone's mode picker: one button in the top bar that opens a modal per mode plus Today. */
export function CalendarNav() {
  const { setCurrentMonth, selectedDate, setSelectedDate, calendarMode, setCalendarMode } = useApp();
  const [open, setOpen] = useState(false);
  const anchor = selectedDate ?? fmt(new Date());
  const nav = { setCurrentMonth, setSelectedDate };
  const current = MODES.find((m) => m.value === calendarMode)!.icon;

  function switchMode(mode: CalendarMode) {
    setCalendarMode(mode);
    if (mode !== 'month') syncMonth(nav, anchor);
    setOpen(false);
  }

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={`Calendar view: ${calendarMode}`}
        title="Calendar view"
        className="icon-btn size-8 border-0 bg-subtle text-ink-muted active:bg-line active:scale-95"
      >
        <Icon name={current} size="base" />
      </button>

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent aria-describedby={undefined} className="max-w-[min(22rem,calc(100%-2rem))]">
          <DialogTitle className="text-h1">View</DialogTitle>

          <div className="space-y-xs">
            {MODES.map(({ value, label, icon, hint }) => (
              <button
                type="button"
                key={value}
                onClick={() => switchMode(value)}
                className={`w-full flex items-center gap-sm p-sm border text-left transition-colors ${
                  calendarMode === value ? 'border-accent bg-subtle-strong' : 'border-line hover:bg-subtle-strong'
                }`}
              >
                <Icon
                  name={icon}
                  size="primary"
                  className={calendarMode === value ? 'text-accent' : 'text-ink-muted'}
                />
                <span className="min-w-0">
                  <span className="block text-sm font-semibold text-ink">{label}</span>
                  <span className="block text-xs text-ink-muted">{hint}</span>
                </span>
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={() => {
              navToday(nav);
              setOpen(false);
            }}
            className="mt-md w-full px-md py-sm bg-accent text-on-accent font-semibold text-sm active:scale-95 transition-transform"
          >
            Jump to today
          </button>
        </DialogContent>
      </Dialog>
    </>
  );
}
