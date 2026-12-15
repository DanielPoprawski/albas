import type { Dispatch, SetStateAction } from 'react';
import { fmt, parse } from './dates';

/**
 * The two pieces of `UiContext` state the calendar navigates with. Passed in
 * rather than read here so these helpers stay plain functions any surface can
 * call without being a React component.
 */
export interface CalendarNavApi {
  setCurrentMonth: Dispatch<SetStateAction<Date>>;
  setSelectedDate: (date: string | null) => void;
}

/** Days on a phone screen at once in week view; the strip scrolls on through the rest. */
export const MOBILE_WEEK_DAYS = 5;

/** First of the month a `YYYY-MM-DD` day falls in. */
export function monthOf(dateStr: string): Date {
  const d = parse(dateStr);
  return new Date(d.getFullYear(), d.getMonth(), 1);
}

/** True when `month` (any day of it) is the month `now` falls in. */
export function isThisMonth(month: Date, now: Date = new Date()): boolean {
  return month.getFullYear() === now.getFullYear() && month.getMonth() === now.getMonth();
}

/** Make the viewed month contain `dateStr`, without re-creating it if it already does. */
export function syncMonth(api: CalendarNavApi, dateStr: string): void {
  const d = parse(dateStr);
  api.setCurrentMonth((m) =>
    m.getFullYear() === d.getFullYear() && m.getMonth() === d.getMonth()
      ? m
      : new Date(d.getFullYear(), d.getMonth(), 1),
  );
}

/** Select a day and show its month — what a search hit or a picker lands on. */
export function jumpTo(api: CalendarNavApi, dateStr: string): void {
  api.setCurrentMonth(monthOf(dateStr));
  api.setSelectedDate(dateStr);
}

export function goToday(api: CalendarNavApi): void {
  jumpTo(api, fmt(new Date()));
}

export function stepMonth(api: CalendarNavApi, dir: 1 | -1): void {
  api.setCurrentMonth((m) => new Date(m.getFullYear(), m.getMonth() + dir, 1));
}

export function stepYear(api: CalendarNavApi, dir: 1 | -1): void {
  api.setCurrentMonth((m) => new Date(m.getFullYear() + dir, m.getMonth(), 1));
}
