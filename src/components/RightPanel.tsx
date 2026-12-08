import { ListsView } from './ListsView';

/** The calendar's companion column: today's habits and tasks beside the month. `AppShell` mounts it for the calendar view only. */
export function RightPanel() {
  return (
    <aside className="flex h-full w-80 flex-none flex-col overflow-hidden">
      <ListsView scope="today" compact />
    </aside>
  );
}
