import { addDays, fmt, parse, shortDate } from './dates';
import { inTauri, isAndroid } from './persistence';
import { expandSeeds, isDoneOn, type Occurrence, shortTime } from './seedLogic';
import type { FirstDayOfWeek, Seed } from './types';

const SENT_KEY = 'albas-reminders-sent';
/** Android only: the alarms handed to the OS, by reminder key. */
const SCHEDULED_KEY = 'albas-reminders-scheduled';
/** Android caps an app at 500 alarms; the nearest ones are the ones that matter. */
const MAX_SCHEDULED = 200;

/** When a seed with no time of its own is reminded on its day. */
const DEFAULT_REMINDER_TIME = '09:00';

interface Reminder {
  key: string;
  /** Stable notification id, so rescheduling replaces the alarm instead of adding one. */
  id: number;
  fireAt: number;
  /** Past this the reminder is no longer worth posting. */
  end: number;
  title: string;
  body: string;
}

/** Occurrence start as epoch ms; an all-day seed anchors at the default reminder time. */
function occStartMs(o: Occurrence): number {
  const d = parse(o.startDate);
  const [h, m] = (o.seed.time ?? DEFAULT_REMINDER_TIME).split(':').map(Number);
  d.setHours(h, m, 0, 0);
  return d.getTime();
}

function hash(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (Math.imul(31, h) + s.charCodeAt(i)) | 0;
  return h;
}

function readMap<T>(key: string): Record<string, T> {
  try {
    return JSON.parse(localStorage.getItem(key) ?? '{}') ?? {};
  } catch {
    return {}; // corrupted store — start fresh
  }
}

/** Every reminder of a not-done occurrence in the next 30 days (the longest preset lead is a week). */
function collect(seeds: Seed[], firstDay: FirstDayOfWeek): Reminder[] {
  const todayStr = fmt(new Date());
  const occs = expandSeeds(
    seeds.filter((s) => s.reminders.length > 0),
    todayStr,
    addDays(todayStr, 30),
    firstDay,
  );
  const out: Reminder[] = [];
  for (const occ of occs) {
    if (isDoneOn(occ.seed, occ.startDate)) continue;
    const { seed } = occ;
    const start = occStartMs(occ);
    const at = seed.time ? ` at ${shortTime(seed.time)}` : '';
    for (const lead of seed.reminders) {
      const key = `${occ.key}:${lead}`;
      const fireAt = start - lead * 60_000;
      const when = fmt(new Date(fireAt)) === occ.startDate ? `today${at}` : `${shortDate(occ.startDate)}${at}`;
      out.push({
        key,
        id: hash(key),
        fireAt,
        // A lead of 0 on an untimed seed means "on the day", so it may fire any time after 09:00;
        // otherwise until the start, with ten minutes' grace so an "at time" reminder survives the poll.
        end: lead === 0 && seed.time === null ? Number.POSITIVE_INFINITY : Math.max(start, fireAt + 10 * 60_000),
        title: seed.title,
        body: seed.track ? `Due ${when}` : `Starts ${when}`,
      });
    }
  }
  return out;
}

/**
 * Notify about occurrences whose reminder (start − lead minutes) has come and that
 * aren't done yet; each occurrence+lead fires at most once, tracked in localStorage.
 * On Android the upcoming ones are also handed to the OS as exact alarms, because
 * the WebView is frozen in the background and nothing here runs at the due time;
 * the desktop plugin ignores `schedule`, so there the caller's poll is the trigger.
 * No-op outside Tauri (plain browser dev server).
 */
export async function remindDue(seeds: Seed[], firstDay: FirstDayOfWeek = 0): Promise<void> {
  if (!inTauri()) return;

  const now = Date.now();
  const all = collect(seeds, firstDay);
  let sent = readMap<number>(SENT_KEY);
  const scheduled = isAndroid() ? readMap<{ at: number; text: string }>(SCHEDULED_KEY) : {};
  // an alarm whose time has passed has fired
  for (const [key, s] of Object.entries(scheduled)) if (s.at <= now) sent[key] = s.at;

  const due = all.filter((r) => r.fireAt <= now && now < r.end && !(r.key in sent));
  const upcoming = isAndroid()
    ? all
        .filter((r) => r.fireAt > now)
        .sort((a, b) => a.fireAt - b.fireAt)
        .slice(0, MAX_SCHEDULED)
    : [];
  const next = Object.fromEntries(upcoming.map((r) => [r.key, { at: r.fireAt, text: `${r.title}\n${r.body}` }]));
  const changed = upcoming.filter(
    (r) => scheduled[r.key]?.at !== next[r.key].at || scheduled[r.key].text !== next[r.key].text,
  );
  // still pending but no longer wanted: deleted, done, or its reminder removed
  const stale = Object.entries(scheduled)
    .filter(([key, s]) => s.at > now && !(key in next))
    .map(([key]) => hash(key));
  if (due.length + changed.length + stale.length === 0) return;

  try {
    const { cancel, isPermissionGranted, requestPermission, Schedule, sendNotification } = await import(
      '@tauri-apps/plugin-notification'
    );

    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === 'granted';
    if (!granted) return;

    for (const r of due) {
      sendNotification({ title: r.title, body: r.body });
      sent[r.key] = r.fireAt;
    }
    if (stale.length > 0) await cancel(stale);
    // the same id replaces the alarm already set for it
    for (const r of changed) {
      sendNotification({
        id: r.id,
        title: r.title,
        body: r.body,
        schedule: Schedule.at(new Date(r.fireAt), false, true),
      });
    }

    // drop entries that fired over 30 days ago so the store stays small
    const cutoff = now - 30 * 86_400_000;
    sent = Object.fromEntries(Object.entries(sent).filter(([, at]) => at > cutoff));
    localStorage.setItem(SENT_KEY, JSON.stringify(sent));
    if (isAndroid()) localStorage.setItem(SCHEDULED_KEY, JSON.stringify(next));
  } catch (err) {
    console.warn('notification failed:', err);
  }
}
