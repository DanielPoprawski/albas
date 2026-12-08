import { useState } from 'react';
import { samePatch } from '@/lib/utils';
import { useApp } from '../../context/AppContext';
import { buildCreate, splitLocation } from '../../createItem';
import { addDays, addMinutes, fmt, nowFloor15 } from '../../dates';
import { type NlDateMatch, stripMatch } from '../../nlDate';
import { isRepeating, resolveColor, targetOf, unitOf, validateSeed } from '../../seedLogic';
import type { ColorKey, NewSeed, Repeat, Routine, Seed } from '../../types';
import { useNlSuggestion } from '../forms/NlDateSuggestion';
import { buildRepeat, draftFromRepeat, type RepeatDraft, repeatError } from '../forms/RepeatField';
import { type FieldKey, OPTIONS, type Props } from './catalog';

/** Everything the modal's rows edit. A field only reaches the seed while its key is in `on`. */
export interface Draft {
  doable: boolean;
  title: string;
  important: boolean;
  color: ColorKey | null;
  /** '' = anytime (a doable, non-repeating seed only). */
  date: string;
  time: string;
  endDate: string;
  endTime: string;
  repeat: RepeatDraft;
  target: number;
  unit: string;
  routine: Routine;
  list: string;
  tags: string[];
  location: string;
  notes: string;
  /** Lead times (minutes) switched on. */
  reminders: Record<number, boolean>;
  on: Set<FieldKey>;
  /**
   * Whether the user hand-edited a date/time field or applied a suggestion —
   * a suggestion auto-applies on submit only when nothing has, so it never
   * silently overrides a date the user actually chose.
   */
  dateTouched: boolean;
}

/**
 * What `commit()` did. A dismiss (scrim, ×, Escape, Android back) closes on
 * anything but `invalid`; the primary button additionally refuses `empty`.
 */
type CommitResult = 'saved' | 'unchanged' | 'empty' | 'invalid';

/** Creating starts with nothing but what the caller asked for. */
function blankDraft(p: Props, selectedDate: string | null): Draft {
  const date = p.defaultDate ?? selectedDate ?? fmt(new Date());
  const time = p.defaultTime ?? nowFloor15();
  const on: FieldKey[] = [];
  // An event starts timed (an hour from now); a to-do starts all-day.
  if (p.defaultTime || (!p.defaultDoable && !p.defaultAllDay)) on.push('time');
  if (p.defaultRepeating) on.push('repeat');
  if (p.defaultList) on.push('list');
  return {
    doable: !!p.defaultDoable,
    title: p.defaultTitle ?? '',
    important: false,
    color: null,
    date,
    time,
    endDate: date,
    endTime: addMinutes(time, 60),
    repeat: draftFromRepeat(p.defaultRepeating ? { type: 'every', n: 1, unit: 'day' } : undefined),
    target: 1,
    unit: '',
    routine: '',
    list: p.defaultList ?? '',
    tags: [],
    location: '',
    notes: '',
    reminders: {},
    on: new Set(on),
    dateTouched: false,
  };
}

/** Editing seeds every row from the stored seed; a row is on when what it holds is not the default. */
function editDraft(edit: Seed, blank: Draft): Draft {
  // Where is the `Location: …` paragraph `buildCreate` folds into the notes.
  const stored = splitLocation(edit.notes);
  const time = edit.time ?? blank.time;
  const rows: Record<FieldKey, boolean> = {
    time: !!edit.time,
    ends: !!(edit.endDate || edit.endTime),
    repeat: isRepeating(edit),
    target: targetOf(edit) > 1 || !!unitOf(edit),
    routine: !!edit.routine,
    list: !!edit.list,
    tags: edit.tags.length > 0,
    location: !!stored.location,
    remind: edit.reminders.length > 0,
    notes: !!stored.notes,
  };
  return {
    ...blank,
    doable: edit.track !== null,
    title: edit.title,
    important: edit.important,
    color: edit.color,
    date: edit.date ?? '',
    time,
    endDate: edit.endDate ?? edit.date ?? blank.date,
    endTime: edit.endTime ?? addMinutes(time, 60),
    repeat: draftFromRepeat(edit.repeat),
    target: targetOf(edit),
    unit: unitOf(edit),
    routine: edit.routine,
    list: edit.list,
    tags: edit.tags,
    location: stored.location,
    notes: stored.notes,
    reminders: Object.fromEntries(edit.reminders.map((m) => [m, true])),
    on: new Set(OPTIONS.map((o) => o.key).filter((k) => rows[k])),
  };
}

/** Pure: what applying the title's date phrase would change, without touching state. */
function applied(draft: Draft, match: NlDateMatch) {
  return {
    title: stripMatch(draft.title, match.matched),
    date: match.start.date,
    time: match.start.time ?? draft.time,
    endDate: match.end?.date ?? match.start.date,
    endTime: match.end?.time ?? (match.start.time ? addMinutes(match.start.time, 60) : draft.endTime),
    setsTime: !!match.start.time,
    setsEnd: !!match.end,
  };
}

/** The When block as stored: '' is null, and an end needs a start time. */
function whenOf(draft: Draft, on: Set<FieldKey>, phrase: ReturnType<typeof applied> | null) {
  const time = on.has('time') ? (phrase?.time ?? draft.time) || null : null;
  return {
    date: (phrase?.date ?? draft.date) || null,
    time,
    endDate: on.has('ends') ? (phrase?.endDate ?? draft.endDate) || null : null,
    endTime: on.has('ends') && time ? (phrase?.endTime ?? draft.endTime) || null : null,
  };
}

/**
 * The repeat rule (only while its row is open), or the message for one that
 * doesn't build: that blocks an explicit save, and a dismiss too once the
 * seed exists — silently rewriting a stored rule is worse than staying open.
 * A brand-new one falls back to not repeating instead.
 */
function ruleOf(draft: Draft, edit: Seed | undefined, lenient: boolean): Repeat | string {
  if (!draft.on.has('repeat')) return { type: 'none' };
  const rule = buildRepeat(draft.repeat, draft.date, edit?.repeat.type === 'every' ? edit.repeat.exdates : undefined);
  if (rule) return rule;
  if (lenient && !edit) return { type: 'none' };
  return repeatError(draft.repeat) ?? 'This repeat rule is incomplete.';
}

/**
 * The seed the draft describes. A field only reaches the payload if its row
 * is actually showing — an unrevealed row's state is a default, not a choice
 * the user made. On an edit that cuts both ways: removing a row clears what
 * it held. `phrase` is an undismissed title suggestion folded in on save.
 */
function toSeed(draft: Draft, repeat: Repeat, phrase: ReturnType<typeof applied> | null): NewSeed {
  const on = new Set(draft.on);
  if (phrase?.setsTime) on.add('time');
  if (phrase?.setsEnd) on.add('ends');
  return buildCreate(phrase?.title ?? draft.title, {
    doable: draft.doable,
    ...whenOf(draft, on, phrase),
    repeat,
    target: on.has('target') ? draft.target : 1,
    unit: on.has('target') ? draft.unit : '',
    location: on.has('location') ? draft.location : '',
    notes: on.has('notes') ? draft.notes : '',
    important: draft.important,
    list: on.has('list') ? draft.list : '',
    tags: on.has('tags') ? draft.tags : [],
    reminders: on.has('remind')
      ? Object.keys(draft.reminders)
          .map(Number)
          .filter((m) => draft.reminders[m])
          .sort((a, b) => a - b)
      : [],
    routine: on.has('routine') ? draft.routine : '',
    color: draft.color,
  });
}

/**
 * The modal's state and what can be done with it: the draft and `patch`, the
 * row switches, the title's date suggestion, and `commit` — validate and
 * persist, pure of navigation; `submit` and `dismiss` decide what a result
 * means for closing. Leaving saves; only Cancel (`cancel`) discards.
 */
export function useDraft(props: Props) {
  const { edit, editDate, onClose, onSubmit } = props;
  const { addSeed, updateSeed, deleteSeed, selectedDate, tagById } = useApp();
  const [draft, setDraft] = useState(() => {
    const blank = blankDraft(props, selectedDate);
    return edit ? editDraft(edit, blank) : blank;
  });
  const patch = (p: Partial<Draft>) => setDraft((d) => ({ ...d, ...p }));
  const [error, setError] = useState('');
  const { suggestion, dismiss: dismissSuggestion } = useNlSuggestion(draft.title);

  const has = (key: FieldKey) => draft.on.has(key);
  const setOn = (key: FieldKey, on: boolean) =>
    setDraft((d) => {
      const next = new Set(d.on);
      if (on) next.add(key);
      else next.delete(key);
      return { ...d, on: next };
    });
  // One field's checkbox in the desktop options pane, or its `+` chip on the phone.
  const toggleField = (key: FieldKey) => {
    if (has(key)) {
      setOn(key, false);
      return;
    }
    setOn(key, true);
    if (key === 'routine' && !draft.routine) patch({ routine: 'morning' });
    // A reminder wants a lead: at the time for a to-do, ten minutes ahead of an event.
    if (key === 'remind' && Object.keys(draft.reminders).length === 0)
      patch({ reminders: { [draft.doable ? 0 : 10]: true } });
  };
  const setDoable = (doable: boolean) =>
    setDraft((d) => {
      const on = new Set(d.on);
      if (!doable) {
        on.delete('target');
        on.delete('routine');
      }
      return { ...d, doable, on };
    });

  const repeating = has('repeat') && draft.repeat.choice !== 'none';
  const options = OPTIONS.filter((o) => !o.when || o.when({ doable: draft.doable, repeating }));
  const autoColor = resolveColor({ color: null, tags: has('tags') ? draft.tags : [] }, tagById);
  // The date is clearable ("anytime") only for a to-do; an event or a repeating seed needs one.
  const clearable = draft.doable && !repeating;
  const canSubmit = draft.title.trim().length > 0;

  function applySuggestion() {
    if (!suggestion) return;
    const next = applied(draft, suggestion);
    setDraft((d) => {
      const on = new Set(d.on);
      if (next.setsTime) on.add('time');
      if (next.setsEnd) on.add('ends');
      return { ...d, ...next, on, dateTouched: true };
    });
  }

  const commit = ({ lenient = false } = {}): CommitResult => {
    setError('');
    if (!canSubmit) return 'empty';
    const rule = ruleOf(draft, edit, lenient);
    if (typeof rule === 'string') {
      setError(rule);
      return 'invalid';
    }
    // An undismissed suggestion the user never hand-edited a date field for
    // (nor already applied) is folded in. Never on an edit: a stored seed must
    // not reschedule itself just because its title reads like a date.
    const seed = toSeed(draft, rule, !edit && !draft.dateTouched && suggestion ? applied(draft, suggestion) : null);
    // The one result that holds the modal open even on a dismiss: an end
    // before its start (or a missing date) is a typo, not something to save quietly.
    const problem = validateSeed(seed);
    if (problem) {
      setError(problem);
      return 'invalid';
    }
    if (edit) {
      // `sort` is the user's drag order, not something the form knows about.
      const { sort: _sort, ...rest } = seed;
      if (samePatch(rest, edit)) return 'unchanged';
      updateSeed(edit.id, rest);
    } else {
      addSeed(seed);
    }
    onSubmit?.({ title: seed.title, fields: { ...seed } });
    return 'saved';
  };

  const submit = () => {
    const result = commit();
    if (result === 'saved' || result === 'unchanged') onClose();
  };

  // Leaving with a title saves it. Only Cancel is an explicit "throw this
  // away" — and a dismiss while the delete confirmation shows is still just a
  // dismiss: it saves and closes, it does not delete.
  const dismiss = () => {
    if (commit({ lenient: true }) !== 'invalid') onClose();
  };

  /** Delete the seed, or for a repeating one just the clicked occurrence, or it and everything after. */
  const remove = (what: 'all' | 'this' | 'future') => {
    if (!edit) return;
    const r = edit.repeat;
    if (what === 'this' && r.type === 'every' && editDate) {
      updateSeed(edit.id, { repeat: { ...r, exdates: [...(r.exdates ?? []), editDate] } });
    } else if (what === 'future' && r.type !== 'none' && editDate && edit.date && addDays(editDate, -1) >= edit.date) {
      updateSeed(edit.id, { repeat: { ...r, until: addDays(editDate, -1) } });
    } else {
      deleteSeed(edit.id); // cutting off before the first occurrence = delete all
    }
    onClose();
  };

  return {
    draft,
    patch,
    edit,
    editDate,
    error,
    suggestion,
    dismissSuggestion,
    applySuggestion,
    has,
    setOn,
    toggleField,
    setDoable,
    options,
    autoColor,
    clearable,
    canSubmit,
    submit,
    dismiss,
    cancel: onClose,
    remove,
  };
}

export type DraftApi = ReturnType<typeof useDraft>;
