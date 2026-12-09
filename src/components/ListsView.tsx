import {
  closestCenter,
  DndContext,
  type DragEndEvent,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
} from '@dnd-kit/core';
import { SortableContext, sortableKeyboardCoordinates, verticalListSortingStrategy } from '@dnd-kit/sortable';
import { useState } from 'react';
import { cn } from '@/lib/utils';
import { useApp } from '../context/AppContext';
import { fmt, weekOf } from '../dates';
import { seedKey } from '../itemKeys';
import {
  byDashboardOrder,
  byHabitOrder,
  bySort,
  dashboardHabits,
  dashboardTasks,
  GENERAL,
  isDone,
  isHabit,
  isTask,
} from '../seedLogic';
import type { Seed } from '../types';
import { useIsCoarsePointer, useIsMobile } from '../useMedia';
import { AddModal } from './AddModal';
import { SelectionBar } from './bulk/SelectionBar';
import { type ListSelection, useListSelection } from './bulk/useListSelection';
import { HabitDrawer } from './habits/HabitDrawer';
import { HabitRow } from './habits/HabitRow';
import { buildHabitData, groupHabits, reorderHabits } from './habits/habitModel';
import { QuickAddField } from './QuickAddField';
import { SearchPalette } from './search/SearchPalette';
import { toSearchItems } from './search/searchItems';
import { TaskRow } from './todo/TaskRow';
import { AccordionHeader } from './ui/accordion-header';
import { SectionHeading } from './ui/section-heading';
import { useInlineEdit } from './useInlineEdit';

/** What every row needs from the page: the day, the selection, and the one open editor. */
interface RowContext {
  today: string;
  selection: ListSelection;
  expandedId: string | null;
  toggleExpanded: (id: string) => void;
  onEdit: (seed: Seed) => void;
}

/**
 * Habits above, to-dos below — the one list page, on the desktop route and
 * the phone's Lists tab. `scope="today"` is the calendar's companion panel:
 * only habits with something to tick this week and the undated, due, overdue
 * or starred to-dos. `compact` is that narrow column: no page header.
 */
export function ListsView({ scope = 'all', compact = false }: { scope?: 'all' | 'today'; compact?: boolean }) {
  const { seeds, lists, firstDayOfWeek, listById, tagById, colorOf, isVisible, showCompleted } = useApp();
  const isMobile = useIsMobile();
  const today = fmt(new Date());

  const visible = seeds.filter(isVisible);
  const habits = (
    scope === 'today'
      ? dashboardHabits(visible, weekOf(new Date(), firstDayOfWeek)[0], today, firstDayOfWeek)
      : visible.filter(isHabit)
  ).sort(byHabitOrder);
  // The full page collects finished to-dos at the bottom; the panel keeps today's ticks in place.
  const tasks = scope === 'today' ? dashboardTasks(visible, today) : visible.filter(isTask);
  const inGroups = scope === 'today' ? tasks : tasks.filter((t) => !isDone(t));
  const general = inGroups.filter((t) => t.list === '').sort(byDashboardOrder);
  const sections = [...lists]
    .sort(bySort)
    .map((l) => ({ id: l.id, name: l.name, tasks: inGroups.filter((t) => t.list === l.id).sort(byDashboardOrder) }))
    .filter((s) => s.tasks.length > 0);
  const completed = scope === 'all' && showCompleted ? tasks.filter(isDone).sort(byDashboardOrder) : [];

  // Selection runs over the rows in the order they are drawn, so a Shift range reads top to bottom.
  const drawn = [...habits, ...general, ...sections.flatMap((s) => s.tasks), ...completed];
  const selection = useListSelection(drawn.map(seedKey), general.map(seedKey));
  const selectedItems =
    selection.selected.size === 0
      ? []
      : toSearchItems(
          drawn.filter((s) => selection.selected.has(seedKey(s))),
          listById,
          tagById,
          colorOf,
          firstDayOfWeek,
          today,
        );

  const { expandedId, toggleExpanded, setEditing, editModal } = useInlineEdit();
  const row: RowContext = { today, selection, expandedId, toggleExpanded, onEdit: setEditing };
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const toggleCollapsed = (id: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  /** The list id to pre-fill when adding from a list's header bar. */
  const [addingIn, setAddingIn] = useState<string | undefined>();

  return (
    <div className={cn('flex h-full min-w-0 flex-1 flex-col overflow-hidden', compact ? 'bg-page' : 'bg-surface')}>
      {!compact && !isMobile && <PageHeader />}
      <div
        className={cn('flex flex-1 flex-col gap-6 overflow-y-auto p-4', compact ? 'scrollbar-hide' : 'max-md:pb-20')}
      >
        {selectedItems.length > 0 && <SelectionBar items={selectedItems} selection={selection} className="mx-0 mb-0" />}
        <HabitsBlock
          habits={habits}
          sortable={scope === 'all'}
          dense={compact}
          collapsed={collapsed}
          onCollapse={toggleCollapsed}
          row={row}
        />
        <TasksBlock
          general={general}
          sections={sections}
          completed={completed}
          collapsed={collapsed}
          onCollapse={toggleCollapsed}
          onAdd={setAddingIn}
          row={row}
        />
      </div>
      {editModal}
      {addingIn !== undefined && (
        <AddModal defaultDoable defaultList={addingIn} onClose={() => setAddingIn(undefined)} />
      )}
    </div>
  );
}

function PageHeader() {
  return (
    <div className="grid shrink-0 grid-cols-[auto_minmax(12.5rem,1fr)_auto] items-center gap-4 border-b border-line px-4 py-3">
      <h1 className="text-h1 font-heading font-bold text-ink">Lists</h1>
      <SearchPalette scope="lists" className="flex w-full max-w-[35rem] justify-self-center" />
      <span aria-hidden />
    </div>
  );
}

/**
 * Habits in the user's order, grouped per the Settings layout (one headerless
 * group when flat), each row opening its drawer; drag to reorder within a
 * group, with a mouse, when there is something to reorder.
 */
function HabitsBlock({
  habits,
  sortable,
  dense,
  collapsed,
  onCollapse,
  row,
}: {
  habits: Seed[];
  sortable: boolean;
  /** The narrow panel: smaller cells, no chevron. */
  dense: boolean;
  collapsed: Set<string>;
  onCollapse: (id: string) => void;
  row: RowContext;
}) {
  const { habitsLayout, firstDayOfWeek, updateSeed } = useApp();
  const coarse = useIsCoarsePointer();
  const draggable = sortable && !coarse && habits.length > 1;
  // The pointer must travel a little first so a click on the handle's row still selects or opens the drawer.
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const groups = groupHabits(habits, habitsLayout);
  const onDragEnd = ({ active, over }: DragEndEvent) => {
    if (!over || active.id === over.id) return;
    const group = groups.find((g) => g.seeds.some((s) => s.id === active.id));
    if (!group?.seeds.some((s) => s.id === over.id)) return;
    for (const patch of reorderHabits(habits, String(active.id), String(over.id))) {
      updateSeed(patch.id, { sort: patch.sort });
    }
  };

  return (
    <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
      <div className="flex flex-col gap-4">
        <SectionHeading className="text-sm font-bold tracking-wider text-accent-deep">Habits</SectionHeading>
        {groups.map(({ key, label, seeds: rows }) => {
          const closed = label !== '' && collapsed.has(`habits:${key}`);
          return (
            <div key={key}>
              {label !== '' && (
                <AccordionHeader
                  name={label}
                  count={rows.length}
                  open={!closed}
                  onToggle={() => onCollapse(`habits:${key}`)}
                />
              )}
              {!closed && (
                <div className="list-rows">
                  <SortableContext items={rows.map((s) => s.id)} strategy={verticalListSortingStrategy}>
                    {rows.map((seed) => {
                      const habit = buildHabitData(seed, firstDayOfWeek, row.today);
                      const open = row.expandedId === seed.id;
                      return (
                        <HabitRow
                          key={seed.id}
                          habit={habit}
                          today={row.today}
                          open={open}
                          onToggleOpen={() => row.toggleExpanded(seed.id)}
                          selected={row.selection.isSelected(seedKey(seed))}
                          onRowClick={(e) => row.selection.onRowClick(e, seedKey(seed))}
                          onContextMenu={row.selection.onContextMenu}
                          draggable={draggable}
                          dense={dense}
                        >
                          {open && <HabitDrawer habit={habit} onEdit={() => row.onEdit(seed)} />}
                        </HabitRow>
                      );
                    })}
                  </SortableContext>
                  {label === '' && <QuickAddField kind="habit" variant="row" />}
                </div>
              )}
            </div>
          );
        })}
        {habitsLayout !== 'flat' && (
          <div className="list-rows">
            <QuickAddField kind="habit" variant="row" />
          </div>
        )}
      </div>
    </DndContext>
  );
}

/**
 * One-time to-dos: the unfiled ones first (where a quick add lands, so never
 * buried), then a collapsible group per list, finished ones last. Finishing
 * a to-do keeps its list and star; it just stops competing for attention.
 */
function TasksBlock({
  general,
  sections,
  completed,
  collapsed,
  onCollapse,
  onAdd,
  row,
}: {
  general: Seed[];
  sections: { id: string; name: string; tasks: Seed[] }[];
  completed: Seed[];
  collapsed: Set<string>;
  onCollapse: (id: string) => void;
  onAdd: (listId: string) => void;
  row: RowContext;
}) {
  const groups = [{ id: '', name: GENERAL, tasks: general }, ...sections].filter((g) => g.tasks.length > 0);
  const taskProps = (task: Seed) => ({
    task,
    today: row.today,
    onEdit: row.onEdit,
    expanded: row.expandedId === task.id,
    onToggleExpand: () => row.toggleExpanded(task.id),
    selected: row.selection.isSelected(seedKey(task)),
    onRowClick: (e: React.MouseEvent) => row.selection.onRowClick(e, seedKey(task)),
    onContextMenu: row.selection.onContextMenu,
  });

  return (
    <div className="flex flex-col gap-4">
      <SectionHeading className="text-sm font-bold tracking-wider text-accent-deep">Tasks</SectionHeading>
      {groups.map((g) => (
        <div key={g.id}>
          <AccordionHeader
            name={g.name}
            count={g.tasks.length}
            open={!collapsed.has(g.id)}
            onToggle={() => onCollapse(g.id)}
            onAdd={() => onAdd(g.id)}
          />
          {!collapsed.has(g.id) && (
            <div className="list-rows border-t-0">
              {g.tasks.map((task) => (
                <TaskRow key={task.id} {...taskProps(task)} />
              ))}
            </div>
          )}
        </div>
      ))}

      {completed.length > 0 && (
        <div>
          {/* The tint and hairline are the muted ink at 8% / 20%. */}
          <div className="mb-2 flex w-full items-center gap-2 border border-dashed border-ink-muted/20 bg-ink-muted/8 px-2 py-1 text-xs font-bold uppercase tracking-[0.04em] text-ink-muted">
            <span className="w-2 h-2 flex-shrink-0 bg-ink-muted" />
            <span className="flex-1">Completed</span>
            <span className="font-semibold normal-case">{completed.length}</span>
          </div>
          <div className="list-rows opacity-55">
            {completed.map((task) => (
              <TaskRow key={task.id} {...taskProps(task)} />
            ))}
          </div>
        </div>
      )}

      {groups.length === 0 && completed.length === 0 && (
        <div className="text-center text-micro text-ink-muted">Nothing here yet — add your first to-do below.</div>
      )}
      <QuickAddField kind="task" />
    </div>
  );
}
