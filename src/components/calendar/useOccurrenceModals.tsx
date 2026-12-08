import { useState } from 'react';
import type { Occurrence } from '../../seedLogic';
import type { Seed } from '../../types';
import { AddModal } from '../AddModal';

/**
 * The two modals every calendar grid opens — edit an occurrence, add at a
 * day (and hour) — and the one rule they share: a shared seed is read-only,
 * so clicking it opens nothing. `modals` is rendered wherever the grid is.
 */
export function useOccurrenceModals() {
  const [editing, setEditing] = useState<{ seed: Seed; date: string } | null>(null);
  const [adding, setAdding] = useState<{ date: string; time?: string; allDay?: boolean } | null>(null);

  const open = (o: Occurrence) => {
    if (o.seed.sharedBy) return;
    setEditing({ seed: o.seed, date: o.startDate });
  };

  const modals = (
    <>
      {editing && <AddModal edit={editing.seed} editDate={editing.date} onClose={() => setEditing(null)} />}
      {adding && (
        <AddModal
          defaultDate={adding.date}
          defaultTime={adding.time}
          defaultAllDay={adding.allDay}
          onClose={() => setAdding(null)}
        />
      )}
    </>
  );

  return { open, add: setAdding, modals };
}
