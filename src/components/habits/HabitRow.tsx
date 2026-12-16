import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { ReactNode } from 'react';
import { cn, onRowKey } from '@/lib/utils';
import { COLOR_CLASSES } from '../../colors';
import { useApp } from '../../context/AppContext';
import { parse, weekOf } from '../../dates';
import type { RowClickResult } from '../bulk/useListSelection';
import { Icon } from '../ui/icon';
import { Dot } from '../ui/tag';
import { HabitStrip } from './HabitStrip';
import { cellsFor, type HabitData } from './habitModel';

/**
 * One habit as a list row, the same on every surface: a drag handle, today's
 * check, identity, this week's cells, and the chevron that opens its drawer
 * (`children`, rendered under the row so it moves with it). Must sit in a
 * `SortableContext`.
 */
export function HabitRow({
  habit,
  today,
  open,
  onToggleOpen,
  selected = false,
  onRowClick,
  onContextMenu,
  draggable = true,
  dense = false,
  children,
}: {
  habit: HabitData;
  today: string;
  open: boolean;
  onToggleOpen: () => void;
  selected?: boolean;
  /** Ctrl/Shift selection; a `'plain'` result means the click should open the drawer instead. */
  onRowClick?: (e: React.MouseEvent) => RowClickResult;
  onContextMenu?: (e: React.MouseEvent) => void;
  /** Show the drag handle (pointless with a single habit, or a finger). */
  draggable?: boolean;
  /** A narrow column: smaller cells, and the row itself is the only way into the drawer. */
  dense?: boolean;
  /** The open drawer. */
  children?: ReactNode;
}) {
  const { toggleDone, firstDayOfWeek, colorOf, iconOf } = useApp();
  const { seed } = habit;
  const color = colorOf(seed);
  const icon = iconOf(seed);
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, transform, transition, isDragging } = useSortable({
    id: seed.id,
  });
  const cells = cellsFor(seed, weekOf(parse(today), firstDayOfWeek), firstDayOfWeek, today);

  const handleClick = (e: React.MouseEvent) => {
    const result = onRowClick ? onRowClick(e) : 'plain';
    if (result === 'plain') onToggleOpen();
  };

  return (
    <div
      ref={setNodeRef}
      className={cn('bg-surface', isDragging && 'relative z-10 shadow-card opacity-90')}
      // dynamic: dnd-kit's live drag offset
      style={{ transform: CSS.Transform.toString(transform), transition }}
    >
      <div
        role="button"
        tabIndex={0}
        aria-expanded={open}
        data-open={open || undefined}
        data-selected={selected || undefined}
        onClick={handleClick}
        onKeyDown={(e) => onRowKey(e, onToggleOpen)}
        onContextMenu={onContextMenu}
        className={cn(
          'flex items-center gap-3 px-3 py-2 cursor-pointer transition-colors duration-150 hover:bg-surface-hover data-[open]:bg-surface-hover',
          selected && 'bg-accent/10 data-[open]:bg-accent/15 ring-1 ring-inset ring-accent/30 border-l-2 border-accent',
        )}
      >
        {draggable && (
          <button
            type="button"
            ref={setActivatorNodeRef}
            aria-label="Drag to reorder"
            title="Drag to reorder"
            onClick={(e) => e.stopPropagation()}
            className="-ml-1 -mr-2 shrink-0 touch-none cursor-grab text-ink-muted hover:text-ink active:cursor-grabbing"
            {...attributes}
            {...listeners}
          >
            <Icon name="drag_indicator" size="micro" />
          </button>
        )}
        <button
          type="button"
          aria-pressed={habit.doneToday}
          title={habit.doneToday ? 'Completed today — click to undo' : 'Mark as done'}
          onClick={(e) => {
            e.stopPropagation();
            toggleDone(seed.id, today);
          }}
          className={cn(
            'group size-[1.375rem] shrink-0 flex items-center justify-center border border-accent transition-colors',
            habit.doneToday
              ? 'bg-accent text-on-accent hover:bg-accent-hover'
              : 'bg-surface text-accent hover:bg-accent-tint',
          )}
        >
          <Icon
            name="check"
            size="micro"
            className={cn('transition-opacity', habit.doneToday ? 'opacity-100' : 'opacity-0 group-hover:opacity-35')}
          />
        </button>

        {/* Phones stack the week under the title so the title keeps the row's width. */}
        <div className="flex min-w-0 flex-1 items-center gap-3 max-md:flex-col max-md:items-stretch max-md:gap-1">
          <span className="flex min-w-0 flex-1 items-center gap-2">
            {icon ? (
              <Icon name={icon} size="micro" className={COLOR_CLASSES[color].text} />
            ) : (
              <Dot color={color} size={10} />
            )}
            <span className="font-heading text-sm font-bold text-ink truncate">{seed.title}</span>
          </span>

          <HabitStrip
            seed={seed}
            cells={cells}
            color={color}
            cellClass={dense ? 'size-3.5' : 'size-4'}
            className="shrink-0"
          />
        </div>

        {!dense && (
          <button
            type="button"
            aria-expanded={open}
            aria-label={open ? 'Hide details' : 'Show details'}
            onClick={(e) => {
              e.stopPropagation();
              onToggleOpen();
            }}
            className="size-7 shrink-0 flex items-center justify-center border border-transparent text-ink-muted transition-colors hover:text-ink hover:border-line hover:bg-subtle"
          >
            <Icon
              name="expand_more"
              size="micro"
              className={cn('transition-transform duration-200', open && 'rotate-180')}
            />
          </button>
        )}
      </div>
      {children}
    </div>
  );
}
