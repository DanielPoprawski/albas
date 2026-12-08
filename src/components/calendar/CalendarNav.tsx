import { useState } from 'react';
import { goToday as navToday, stepPeriod, syncMonth } from '../../calendarNav';
import { useApp } from '../../context/AppContext';
import { fmt } from '../../dates';
import type { CalendarMode } from '../../types';
import { IconButton } from '../ui/button';
import { Dialog, DialogContent, DialogTitle } from '../ui/dialog';
import { Icon } from '../ui/icon';

const MODES: { value: CalendarMode; label: string; icon: string; hint: string }[] = [
  { value: 'month', label: 'Month', icon: 'calendar_view_month', hint: 'The whole month at a glance' },
  { value: 'week', label: 'Week', icon: 'calendar_view_week', hint: 'Seven days, hour by hour' },
  { value: 'day', label: 'Day', icon: 'calendar_view_day', hint: 'One day, hour by hour' },
];

/**
 * The calendar's own navigation. On desktop it's prev/next arrows, the three
 * mode buttons and Today; on the phone (`compact`) it's one calendar button in
 * the top bar's left corner that opens the mode picker, with Today inside —
 * every phone grid swipes, so arrows would be a second control for a gesture
 * that's already there.
 */
export function CalendarNav({ compact = false }: { compact?: boolean }) {
  const { setCurrentMonth, selectedDate, setSelectedDate, calendarMode, setCalendarMode } = useApp();
  const anchor = selectedDate ?? fmt(new Date());
  const nav = { setCurrentMonth, setSelectedDate };

  function switchMode(mode: CalendarMode) {
    setCalendarMode(mode);
    if (mode !== 'month') syncMonth(nav, anchor);
  }

  if (compact) return <ModeModal mode={calendarMode} onPick={switchMode} onToday={() => navToday(nav)} />;

  return (
    <div className="flex items-center gap-sm">
      <div className="flex items-center bg-subtle-strong p-xs">
        <IconButton variant="accent2" onClick={() => stepPeriod(nav, calendarMode, anchor, -1)} aria-label="Previous">
          <Icon name="chevron_left" size="base" />
        </IconButton>
        <IconButton variant="accent2" onClick={() => stepPeriod(nav, calendarMode, anchor, 1)} aria-label="Next">
          <Icon name="chevron_right" size="base" />
        </IconButton>
      </div>
      <div className="flex items-center gap-xs">
        <div className="flex items-center bg-subtle-strong p-xs gap-0.5">
          {MODES.map(({ value, label }) => (
            <button
              type="button"
              key={value}
              onClick={() => switchMode(value)}
              aria-pressed={calendarMode === value}
              className={`px-md py-xs font-semibold text-xs transition-colors ${
                calendarMode === value
                  ? 'bg-accent text-on-accent'
                  : 'text-ink-muted hover:text-ink hover:bg-line-strong'
              }`}
            >
              {label}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={() => navToday(nav)}
          className="px-md py-xs font-semibold text-xs text-ink-muted bg-subtle-strong hover:text-ink hover:bg-line-strong transition-colors"
        >
          Today
        </button>
      </div>
    </div>
  );
}

/** The phone's mode picker: a modal with a legible row per mode, and Today. */
function ModeModal({
  mode,
  onPick,
  onToday,
}: {
  mode: CalendarMode;
  onPick: (mode: CalendarMode) => void;
  onToday: () => void;
}) {
  const [open, setOpen] = useState(false);
  const current = MODES.find((m) => m.value === mode)!.icon;

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={`Calendar view: ${mode}`}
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
                onClick={() => {
                  onPick(value);
                  setOpen(false);
                }}
                className={`w-full flex items-center gap-sm p-sm border text-left transition-colors ${
                  mode === value ? 'border-accent bg-subtle-strong' : 'border-line hover:bg-subtle-strong'
                }`}
              >
                <Icon name={icon} size="primary" className={mode === value ? 'text-accent' : 'text-ink-muted'} />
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
              onToday();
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
