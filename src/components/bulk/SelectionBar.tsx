import { cn } from '@/lib/utils';
import { useApp } from '../../context/AppContext';
import { bySort, GENERAL, isTask } from '../../seedLogic';
import type { SearchItem } from '../search/types';
import { Select } from '../ui/select';
import { BulkNotice, DeleteConfirm } from './BulkControls';
import { plural, useBulkActions } from './useBulkActions';
import type { ListSelection } from './useListSelection';

/**
 * The strip under a list view's header while rows are selected: the count,
 * the three selection shortcuts, and the bulk edits from `useBulkActions` —
 * the same callbacks the search palette's panel runs.
 */
export function SelectionBar({
  items,
  selection,
  className,
}: {
  items: SearchItem[];
  selection: ListSelection;
  className?: string;
}) {
  const { lists } = useApp();
  const actions = useBulkActions(items);
  const n = items.length;
  // A list and a due day are to-do things; a habit has neither.
  const allTasks = items.every((i) => isTask(i.seed));

  const listOptions = [
    { value: '', label: GENERAL },
    ...[...lists].sort(bySort).map((l) => ({ value: l.id, label: l.name })),
  ];
  // The list every selected seed shares, or General when they differ.
  const firstList = items[0]?.seed.list ?? '';
  const common = items.every((i) => i.seed.list === firstList) ? firstList : '';

  return (
    <div className={cn('panel mx-4 mb-4 flex flex-col', className)} role="region" aria-label="Selection">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2">
        <span className="text-xs font-bold text-ink">{plural(n, 'item')} selected</span>
        <button
          type="button"
          onClick={selection.selectAll}
          className="text-xs font-medium text-ink-secondary hover:text-ink hover:underline"
        >
          Select all
        </button>
        <button
          type="button"
          onClick={selection.deselectAll}
          className="text-xs font-medium text-ink-secondary hover:text-ink hover:underline"
        >
          Deselect all
        </button>
        <button
          type="button"
          onClick={selection.selectGeneral}
          className="text-xs font-medium text-ink-secondary hover:text-ink hover:underline"
        >
          Select General
        </button>

        <span className="h-4 w-px bg-line" aria-hidden />

        <button type="button" onClick={actions.complete} className="button-small">
          Complete
        </button>
        <button type="button" onClick={actions.uncomplete} className="button-small">
          Uncomplete
        </button>
        <button type="button" onClick={() => actions.setImportant(true)} className="button-small">
          Star
        </button>
        <button type="button" onClick={() => actions.setImportant(false)} className="button-small">
          Unstar
        </button>
        {allTasks && (
          <>
            <label className="flex items-center gap-2 text-xs text-ink-secondary">
              List
              <Select options={listOptions} value={common} onChange={actions.applyList} className="w-auto" />
            </label>
            <button
              type="button"
              onClick={() => actions.applyShift(-1)}
              className="button-small"
              aria-label="Shift one day earlier"
            >
              −1d
            </button>
            <button
              type="button"
              onClick={() => actions.applyShift(1)}
              className="button-small"
              aria-label="Shift one day later"
            >
              +1d
            </button>
          </>
        )}

        <DeleteConfirm
          n={n}
          onDelete={() => {
            actions.applyDelete();
            selection.deselectAll();
          }}
          className="ml-auto"
        />
      </div>
      <BulkNotice notice={actions.notice} />
    </div>
  );
}
