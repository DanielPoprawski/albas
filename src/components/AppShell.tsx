import { useEffect, useState } from 'react';
import { cn, initialsOf } from '@/lib/utils';
import { goToday, stepMonth, stepYear } from '../calendarNav';
import { useApp } from '../context/AppContext';
import { fmt, stampLabel, timeAgo } from '../dates';
import { remindDue } from '../notifications';
import { inTauri } from '../persistence';
import { useEditorMode, useShortcuts } from '../shortcuts';
import type { ActiveView } from '../types';
import { useIsMobile } from '../useMedia';
import { AddModal } from './AddModal';
import { MonthView } from './calendar/MonthView';
import { WeekView } from './calendar/WeekView';
import { HomeView } from './HomeView';
import { ListsView } from './ListsView';
import { Logo } from './Logo';
import { RightPanel } from './RightPanel';
import { Settings } from './Settings';
import { SidebarOrganize } from './sidebar/SidebarOrganize';
import { Icon } from './ui/icon';
import { Welcome } from './Welcome';

export function AppShell() {
  const isMobile = useIsMobile();
  const {
    activeView,
    setActiveView,
    calendarMode,
    allSeeds,
    loaded,
    welcomeDone,
    firstDayOfWeek,
    selectedDate,
    setSelectedDate,
    setCurrentMonth,
    setInserting,
    setSelectedKeys,
    showRightPanel,
  } = useApp();
  const calNav = { setCurrentMonth, setSelectedDate };

  // The bottom bar's mode: INSERT while something editable has the keyboard.
  useEditorMode(setInserting);
  // A selection belongs to the list it was made in.
  useEffect(() => setSelectedKeys(new Set()), [activeView]);

  // Ctrl+N's target, owned here rather than threaded through every screen so
  // it works no matter which route is active.
  const [addRequest, setAddRequest] = useState<{ doable: boolean; date: string } | null>(null);

  useShortcuts({
    newItem() {
      const date = selectedDate ?? fmt(new Date());
      if (activeView === 'calendar') setAddRequest({ doable: false, date });
      else if (activeView === 'lists') setAddRequest({ doable: true, date });
      // settings: no item to create.
    },
    navigate: setActiveView,
    // The calendar keys only mean something on the calendar screen.
    calendarToday() {
      if (activeView === 'calendar') goToday(calNav);
    },
    calendarStepMonth(dir) {
      if (activeView === 'calendar') stepMonth(calNav, dir);
    },
    calendarStepYear(dir) {
      if (activeView === 'calendar') stepYear(calNav, dir);
    },
  });

  // Remind about upcoming seeds on launch, then re-check periodically.
  // 5-minute cadence so short leads (10 min) can't fall between polls; each
  // occurrence+lead fires at most once. On Android this also (re)schedules the
  // OS alarms, which is what fires while the app is in the background.
  useEffect(() => {
    if (!loaded) return; // don't notify against empty pre-load state
    const check = () => remindDue(allSeeds, firstDayOfWeek);
    void check();
    const id = setInterval(check, 5 * 60 * 1000);
    return () => clearInterval(id);
  }, [allSeeds, loaded, firstDayOfWeek]);

  if (!loaded) return null; // load is a few ms; avoids an empty flicker
  // Accounts are a Tauri-only feature (the browser dev server has no sync), so
  // the gate never appears there. Dismissing it or signing in flips welcomeDone.
  if (inTauri() && !welcomeDone) return <Welcome />;

  return (
    <div className="flex h-screen flex-col">
      <div className="flex flex-1 overflow-hidden max-md:flex-col">
        <Sidebar />

        {/* The content slot. A flex row, so a two-column screen is simply two
            children of it; single-column screens fill it. */}
        <div className="flex min-w-0 flex-1 overflow-hidden bg-surface max-md:flex-col">
          {/* Under 768px the sidebar and the bottom bar are both display:none —
              HomeView brings its own header and tab bar, which is the whole of
              the mobile chrome. Every other route gets an explicit back bar here. */}
          {isMobile && activeView !== 'calendar' && (
            <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line bg-surface px-2">
              <button
                type="button"
                className="flex cursor-pointer items-center gap-1 text-xs font-semibold text-accent"
                onClick={() => setActiveView('calendar')}
              >
                <span aria-hidden="true">←</span> Back
              </button>
              {/* mr-12 balances the back button so the title sits centred in the bar. */}
              <span className="mr-12 flex-1 text-center font-heading text-sm font-bold text-ink">
                {activeView === 'settings' ? 'Settings' : 'Lists'}
              </span>
            </div>
          )}

          {activeView === 'calendar' &&
            (isMobile ? (
              <HomeView />
            ) : (
              // No navigation row here: the desktop header lives in MonthViewDesktop.
              <div className="flex-1 min-w-0 flex flex-col h-full min-h-0 bg-surface">
                {calendarMode === 'month' && <MonthView />}
                {calendarMode === 'week' && <WeekView visible={7} />}
                {calendarMode === 'day' && <WeekView visible={1} />}
              </div>
            ))}
          {activeView === 'calendar' && !isMobile && showRightPanel && <RightPanel />}

          {activeView === 'lists' && <ListsView />}

          {activeView === 'settings' && (
            <div className="min-w-0 flex-1 overflow-y-auto p-6 max-md:p-4">
              <Settings />
            </div>
          )}
        </div>
      </div>

      <BottomBar />

      {/* Ctrl+N's modal — mounted at the shell so it works from any route. */}
      {addRequest && (
        <AddModal defaultDoable={addRequest.doable} defaultDate={addRequest.date} onClose={() => setAddRequest(null)} />
      )}
    </div>
  );
}

function Sidebar() {
  const { activeView } = useApp();
  return (
    <aside className="sidebar max-md:hidden">
      <div className="flex items-center gap-2 font-heading text-base font-bold text-ink">
        <span className="gradient-accent text-on-accent flex size-5 shrink-0 items-center justify-center font-heading text-xs font-bold">
          {/* The app mark, drawn rather than lettered — same glyph as public/icons/albas-mark-glyph.svg. */}
          <Logo variant="bw" width={20} height={20} aria-hidden="true" />
        </span>
        Albas
      </div>

      <div className="flex flex-col gap-2">
        <div className="sidebar-title">Menu</div>
        <NavLink view="calendar" label="Dashboard" icon="grid_view" />
        <NavLink view="lists" label="Lists" icon="checklist" />
      </div>

      {/* Lists and tags filter every screen but Settings */}
      {activeView !== 'settings' && (
        <div className="flex flex-col gap-2">
          <SidebarOrganize />
        </div>
      )}

      <div className="flex flex-col gap-2 mt-auto">
        <NavLink view="settings" label="Settings" icon="settings" />
      </div>
    </aside>
  );
}

function NavLink({ view, label, icon }: { view: ActiveView; label: string; icon: string }) {
  const { activeView, setActiveView } = useApp();
  return (
    // A real anchor, so a destination has a hover target, a focus ring and a
    // middle-click affordance. The href is the hash the route would have if
    // this app ever grows a router; navigation itself is still state.
    <a
      href={`#/${view}`}
      aria-current={activeView === view ? 'page' : undefined}
      className={cn('sidebar-item', activeView === view && 'active')}
      onClick={(e) => {
        e.preventDefault();
        setActiveView(view);
      }}
    >
      <Icon name={icon} size="base" />
      {label}
    </a>
  );
}

/**
 * The strip along the bottom edge: mode and version on the left, sync state
 * and the account on the right. Identical on every route — it belongs to the
 * shell, not to any screen.
 */
function BottomBar() {
  const { signedIn, syncAccount, lastSync, syncing, syncNow, mode } = useApp();
  // Re-render on a timer so "5m ago" ages on its own without a sync running.
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(id);
  }, []);

  const canSync = signedIn && inTauri();
  const label = syncing
    ? 'Syncing…'
    : lastSync
      ? `${stampLabel(lastSync, now)} · ${timeAgo(lastSync, now)}`
      : canSync
        ? 'Never synced'
        : 'Not signed in';

  const name = syncAccount ?? (signedIn ? 'Sync token' : 'Local');

  return (
    <div className="flex h-8 shrink-0 items-center justify-between border-t border-line bg-surface px-4 text-xs text-ink-secondary max-md:hidden">
      <div className="flex items-center gap-3">
        {/* Vim-style statusline: NORMAL = the single-key shortcuts are live,
            INSERT = an input has the keyboard, VISUAL = items are selected. */}
        <span
          className={cn(
            'micro-label px-2 py-0.5',
            mode === 'INSERT' && 'bg-accent text-on-accent',
            mode === 'VISUAL' && 'bg-selection text-selection-ink',
            mode === 'NORMAL' && 'bg-subtle text-ink-secondary',
          )}
          aria-live="polite"
        >
          {mode}
        </span>
        <span className="font-semibold text-ink">v{__APP_VERSION__}</span>
      </div>
      <div className="flex items-center gap-3">
        <button
          type="button"
          className="flex cursor-pointer items-center gap-2 hover:text-accent"
          disabled={!canSync || syncing}
          title={canSync ? 'Sync now' : 'Sync is off until an account is set up'}
          onClick={() => {
            // The bar has room for a word, not a reason; Settings → Account &
            // sync runs the same call and reports what went wrong.
            if (canSync && !syncing) void syncNow().catch(() => {});
          }}
        >
          <span aria-hidden="true">↻</span>
          {label}
        </button>
        <span className="h-3.5 w-px bg-line" />
        <span className="flex items-center gap-2">
          <span className="flex size-5 shrink-0 items-center justify-center bg-accent text-xs font-semibold text-on-accent">
            {initialsOf(name)}
          </span>
          {name}
        </span>
      </div>
    </div>
  );
}
