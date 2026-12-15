//! The five tools: their schemas, and the mapping between a seed's sync
//! payload (the encoding `src-tauri/src/db.rs` `upsert_seed` writes — JSON
//! columns as text, `''` for no colour or track, booleans as 0/1) and the
//! item shape a model reads and writes. The kind rules mirror
//! `src/seedLogic.ts`: no track = event, else repeat none = to-do, else habit.

use crate::{new_id, today_utc, Row, Store, PK_SEP};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Caps `list_items`, so one call cannot flood a model's context.
const MAX_ITEMS: usize = 200;
const KINDS: [&str; 3] = ["event", "todo", "habit"];

type Res<T> = Result<T, String>;

pub(crate) fn list() -> Value {
    let fields = json!({
        "title": { "type": "string" },
        "kind": {
            "type": "string", "enum": KINDS,
            "description": "event: on the calendar, not ticked off (may repeat). todo: one-off, ticked off. habit: repeating, ticked off; needs date and repeat."
        },
        "date": { "type": ["string", "null"], "description": "YYYY-MM-DD: the day, or a repeat's first occurrence. null = anytime (todos only)." },
        "time": { "type": ["string", "null"], "description": "HH:MM 24h start; null = all day." },
        "end_date": { "type": ["string", "null"], "description": "YYYY-MM-DD inclusive last day of a multi-day item." },
        "end_time": { "type": ["string", "null"], "description": "HH:MM 24h end." },
        "notes": { "type": "string" },
        "repeat": {
            "type": "object",
            "description": "{\"type\":\"none\"}; or {\"type\":\"every\",\"n\":1,\"unit\":\"day|week|month|year\",\"days\":[1,3] (weekly: weekdays, 0=Sun),\"until\":\"YYYY-MM-DD\"|null,\"fromDone\":true (counts from the last completion)}; or {\"type\":\"timesPer\",\"times\":3,\"per\":\"week|month\"}."
        },
        "reminders": {
            "type": "array", "items": { "type": "integer", "minimum": 0 },
            "description": "Minutes before the start to notify: 0 = at the start, 60 = an hour before, 1440 = a day before."
        },
        "list": { "type": ["string", "null"], "description": "Name of one of the user's lists; null or \"\" = none." },
        "tags": { "type": "array", "items": { "type": "string" }, "description": "Names of the user's tags; the last sets the colour." },
        "important": { "type": "boolean" },
        "target": { "type": "integer", "minimum": 1, "description": "Habits: amount per occurrence, e.g. 8 (glasses). Omit for a plain check." },
        "unit": { "type": "string", "description": "Habits: what target counts, e.g. \"glasses\"." }
    });
    let mut update = fields.clone();
    update["id"] = json!({ "type": "string" });
    let id_only = json!({ "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] });
    json!([
        {
            "name": "list_items",
            "title": "List items",
            "description": "The user's events, todos and habits, with their list and tag names. With from/to, only items on those days; a repeating item is returned once, with its rule, when it may occur in the range. Undated todos appear only without a range.",
            "inputSchema": { "type": "object", "properties": {
                "from": { "type": "string", "description": "YYYY-MM-DD, inclusive." },
                "to": { "type": "string", "description": "YYYY-MM-DD, inclusive." },
                "query": { "type": "string", "description": "Text to find in titles and notes (case-insensitive)." },
                "kind": { "type": "string", "enum": KINDS }
            } },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "create_item",
            "title": "Create item",
            "description": "Adds an event, todo or habit, optionally with reminders.",
            "inputSchema": { "type": "object", "properties": fields, "required": ["title", "kind"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false }
        },
        {
            "name": "update_item",
            "title": "Update item",
            "description": "Changes the given fields of an item; null clears a date or time. Omitted fields keep their value.",
            "inputSchema": { "type": "object", "properties": update, "required": ["id"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "complete_item",
            "title": "Tick off item",
            "description": "Marks a todo or one day of a habit done (or not done with done=false).",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string" },
                "date": { "type": "string", "description": "YYYY-MM-DD occurrence; required for habits. Todos default to their date, else today." },
                "done": { "type": "boolean", "default": true },
                "value": { "type": "number", "description": "Count habits: amount done; defaults to the target." }
            }, "required": ["id"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "delete_item",
            "title": "Delete item",
            "description": "Deletes an item (and every occurrence of a repeating one).",
            "inputSchema": id_only,
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true }
        }
    ])
}

/// A `tools/call`. Tool failures are results with `isError`, so the model
/// reads them; only an unknown tool is a protocol error.
pub(crate) fn call(store: &mut impl Store, params: &Value) -> Result<Value, (i64, String)> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let empty = json!({});
    let args = params
        .get("arguments")
        .filter(|a| a.is_object())
        .unwrap_or(&empty);
    let out = match name {
        "list_items" => list_items(store, args),
        "create_item" => create_item(store, args),
        "update_item" => update_item(store, args),
        "complete_item" => complete_item(store, args),
        "delete_item" => delete_item(store, args),
        _ => return Err((-32602, format!("Unknown tool: {name}"))),
    };
    let (text, is_error) = match out {
        Ok(v) => (v.to_string(), false),
        Err(e) => (e, true),
    };
    Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
}

fn list_items(store: &mut impl Store, args: &Value) -> Res<Value> {
    let from = opt_date(args, "from")?;
    let to = opt_date(args, "to")?;
    let query = args["query"].as_str().map(str::to_lowercase);
    let kind = args["kind"].as_str();
    let names = Names::load(store)?;
    let done = done_by_seed(store)?;
    let mut hits = Vec::new();
    for (id, p) in store.rows("seeds")? {
        let haystack = format!("{}\n{}", text(&p, "title"), text(&p, "notes")).to_lowercase();
        if kind.is_some_and(|k| k != kind_of(&p))
            || query.as_ref().is_some_and(|q| !haystack.contains(q))
            || !in_range(&p, from, to)
        {
            continue;
        }
        let key = format!("{} {}", opt(&p, "date").unwrap_or("~"), text(&p, "time"));
        let ticks = done.get(&id).map_or(&[][..], Vec::as_slice);
        hits.push((key, item(&id, &p, &names, ticks, (from, to))));
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0));
    let truncated = hits.len() > MAX_ITEMS;
    let items: Vec<Value> = hits.into_iter().take(MAX_ITEMS).map(|h| h.1).collect();
    let pick = |v: &[(String, String)]| v.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>();
    Ok(json!({
        "items": items,
        "truncated": truncated,
        "lists": pick(&names.lists),
        "tags": pick(&names.tags),
    }))
}

fn create_item(store: &mut impl Store, args: &Value) -> Res<Value> {
    if args.get("kind").is_none() {
        return Err("kind is required: event, todo or habit.".into());
    }
    let Value::Object(mut p) = json!({
        "title": "", "notes": "", "color": "", "list": "", "tags": "[]", "important": 0,
        "sort": 0, "routine": "", "created_at": today_utc(), "date": null, "time": null,
        "end_date": null, "end_time": null, "repeat": r#"{"type":"none"}"#, "track": "",
        "reminders": "[]"
    }) else {
        unreachable!()
    };
    let names = Names::load(store)?;
    apply(&mut p, args, &names)?;
    let id = new_id();
    store.put("seeds", &id, p.clone(), false)?;
    Ok(item(&id, &p, &names, &[], (None, None)))
}

fn update_item(store: &mut impl Store, args: &Value) -> Res<Value> {
    let (id, mut p) = find(store, args)?;
    let names = Names::load(store)?;
    apply(&mut p, args, &names)?;
    store.put("seeds", &id, p.clone(), false)?;
    let done = done_by_seed(store)?.remove(&id).unwrap_or_default();
    Ok(item(&id, &p, &names, &done, (None, None)))
}

fn complete_item(store: &mut impl Store, args: &Value) -> Res<Value> {
    let (id, p) = find(store, args)?;
    if kind_of(&p) == "event" {
        return Err("Events can't be ticked off; only todos and habits.".into());
    }
    let date = match opt_date(args, "date")? {
        Some(d) => d.to_string(),
        None if repeats(&p) => return Err("date is required for a habit: which day?".into()),
        None => opt(&p, "date").map_or_else(today_utc, str::to_string),
    };
    let done = match args.get("done") {
        None => true,
        Some(v) => v.as_bool().ok_or("done must be true or false.")?,
    };
    let prefix = format!("{id}{PK_SEP}");
    if !done {
        // A one-off counts as done on any day, so un-ticking clears them all.
        for (pk, _) in store.rows("done")? {
            if pk.starts_with(&prefix) && (!repeats(&p) || pk[prefix.len()..] == date) {
                store.put("done", &pk, row(json!({ "value": 0 })), true)?;
            }
        }
        return Ok(json!({ "id": id, "done": false }));
    }
    let target = target_of(&p);
    let value = match args.get("value") {
        None => target,
        Some(v) => v
            .as_f64()
            .filter(|v| *v > 0.0)
            .ok_or("value must be a positive number.")?,
    };
    store.put(
        "done",
        &format!("{prefix}{date}"),
        row(json!({ "value": value })),
        false,
    )?;
    Ok(json!({ "id": id, "date": date, "value": value, "done": value >= target }))
}

fn delete_item(store: &mut impl Store, args: &Value) -> Res<Value> {
    let (id, p) = find(store, args)?;
    let title = p["title"].clone();
    store.put("seeds", &id, p, true)?;
    Ok(json!({ "id": id, "title": title, "deleted": true }))
}

/// Writes `args` onto a seed payload, then checks the result as a whole.
fn apply(p: &mut Row, args: &Value, names: &Names) -> Res<()> {
    for (key, v) in args.as_object().into_iter().flatten() {
        let k = key.as_str();
        let value = match k {
            "title" => json!(v
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or("title must be non-empty text.")?),
            "notes" => json!(v.as_str().ok_or("notes must be text.")?),
            "date" | "end_date" => nullable(v, k, is_date, "YYYY-MM-DD")?,
            "time" | "end_time" => nullable(v, k, is_time, "HH:MM (24h)")?,
            "repeat" => json!(repeat(v)?.to_string()),
            "reminders" => {
                let mut mins = v
                    .as_array()
                    .and_then(|a| a.iter().map(Value::as_u64).collect::<Option<Vec<_>>>())
                    .ok_or("reminders must be a list of whole minutes.")?;
                mins.sort_unstable();
                mins.dedup();
                json!(json!(mins).to_string())
            }
            "list" => match v.as_str() {
                None if v.is_null() => json!(""),
                Some("") => json!(""),
                Some(name) => json!(Names::id_of(&names.lists, "list", name)?),
                None => return Err("list must be a list name.".into()),
            },
            "tags" => {
                let ids = v
                    .as_array()
                    .ok_or("tags must be a list of tag names.")?
                    .iter()
                    .map(|t| {
                        let name = t.as_str().ok_or("tags must be a list of tag names.")?;
                        Names::id_of(&names.tags, "tag", name)
                    })
                    .collect::<Res<Vec<_>>>()?;
                json!(json!(ids).to_string())
            }
            "important" => json!(i64::from(
                v.as_bool().ok_or("important must be true or false.")?
            )),
            "id" | "kind" | "target" | "unit" => continue,
            other => return Err(format!("Unknown field: {other}.")),
        };
        p.insert(key.clone(), value);
    }

    // What ticking it off means: nothing (event), a check, or a count.
    let kind = match args.get("kind") {
        None => kind_of(p),
        Some(k) => k
            .as_str()
            .and_then(|k| KINDS.into_iter().find(|x| *x == k))
            .ok_or("kind must be event, todo or habit.")?,
    };
    let old = parsed(p, "track");
    let target = match args.get("target") {
        None => old["target"].as_u64().unwrap_or(1),
        Some(v) => v
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or("target must be a whole number of at least 1.")?,
    };
    let unit = match args.get("unit") {
        None => old["unit"].as_str().unwrap_or("").to_string(),
        Some(v) => v.as_str().ok_or("unit must be text.")?.trim().to_string(),
    };
    let track = match kind {
        "event" => String::new(),
        _ if target > 1 || !unit.is_empty() => {
            json!({ "kind": "count", "unit": unit, "target": target }).to_string()
        }
        _ => json!({ "kind": "check" }).to_string(),
    };
    p.insert("track".into(), json!(track));

    match kind {
        "todo" if repeats(p) && args.get("repeat").is_some() => {
            return Err("A todo doesn't repeat: use kind habit, or event.".into())
        }
        "todo" => {
            p.insert("repeat".into(), json!(r#"{"type":"none"}"#));
        }
        "habit" if !repeats(p) => {
            return Err(
                r#"A habit needs a repeat rule, e.g. {"type":"every","n":1,"unit":"day"}."#.into(),
            )
        }
        _ => {}
    }
    if text(p, "title").is_empty() {
        return Err("title is required.".into());
    }
    let date = opt(p, "date");
    if date.is_none() {
        if repeats(p) {
            return Err("A repeating item needs a date: its first occurrence.".into());
        }
        if opt(p, "time").is_some() || opt(p, "end_date").is_some() {
            return Err("time and end_date need a date.".into());
        }
    }
    if let (Some(d), Some(e)) = (date, opt(p, "end_date")) {
        if e < d {
            return Err("end_date is before date.".into());
        }
    }
    if opt(p, "end_time").is_some() && opt(p, "time").is_none() {
        return Err("end_time needs a time.".into());
    }
    Ok(())
}

fn repeat(v: &Value) -> Res<Value> {
    const HELP: &str = r#"repeat must be {"type":"none"}, {"type":"every","n":1,"unit":"day|week|month|year"} or {"type":"timesPer","times":3,"per":"week|month"}."#;
    let at_least_one = |k: &str| v[k].as_u64().is_some_and(|n| n >= 1);
    let until_ok = v
        .get("until")
        .is_none_or(|u| u.is_null() || u.as_str().is_some_and(is_date));
    let ok = match v["type"].as_str() {
        Some("none") => return Ok(json!({ "type": "none" })),
        Some("every") => {
            let unit = v["unit"].as_str().unwrap_or("");
            let days_ok = v.get("days").is_none_or(|d| {
                unit == "week"
                    && d.as_array()
                        .is_some_and(|a| a.iter().all(|x| x.as_u64().is_some_and(|x| x <= 6)))
            });
            at_least_one("n") && ["day", "week", "month", "year"].contains(&unit) && days_ok
        }
        Some("timesPer") => {
            at_least_one("times") && ["week", "month"].contains(&v["per"].as_str().unwrap_or(""))
        }
        _ => false,
    };
    if ok && until_ok {
        Ok(v.clone())
    } else {
        Err(HELP.into())
    }
}

/// A seed as a model sees it: names instead of ids, JSON columns parsed.
fn item(
    id: &str,
    p: &Row,
    names: &Names,
    done: &[(String, f64)],
    range: (Option<&str>, Option<&str>),
) -> Value {
    let kind = kind_of(p);
    let tags: Vec<&str> = parsed(p, "tags")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Names::name_of(&names.tags, t.as_str()?))
        .collect();
    let mut out = json!({
        "id": id,
        "title": p["title"],
        "kind": kind,
        "date": p.get("date"),
        "time": p.get("time"),
        "endDate": p.get("end_date"),
        "endTime": p.get("end_time"),
        "reminders": parsed(p, "reminders"),
        "list": Names::name_of(&names.lists, text(p, "list")),
        "tags": tags,
        "important": p["important"].as_i64().unwrap_or(0) != 0,
    });
    if !text(p, "notes").is_empty() {
        out["notes"] = p["notes"].clone();
    }
    if repeats(p) {
        out["repeat"] = parsed(p, "repeat");
    }
    let track = parsed(p, "track");
    if track["kind"] == "count" {
        out["target"] = track["target"].clone();
        out["unit"] = track["unit"].clone();
    }
    let target = target_of(p);
    let mut days: Vec<&str> = done
        .iter()
        .filter(|(d, v)| {
            *v >= target
                && range.0.is_none_or(|f| d.as_str() >= f)
                && range.1.is_none_or(|t| d.as_str() <= t)
        })
        .map(|(d, _)| d.as_str())
        .collect();
    days.sort_unstable();
    match kind {
        "todo" => out["done"] = json!(!days.is_empty()),
        "habit" => out["doneDates"] = json!(days[days.len().saturating_sub(10)..]),
        _ => {}
    }
    out
}

/// Whether a seed may fall within `[from, to]`. A repeating one is judged by
/// its series bounds only; expanding occurrences is `seedLogic.ts`'s job.
fn in_range(p: &Row, from: Option<&str>, to: Option<&str>) -> bool {
    if from.is_none() && to.is_none() {
        return true;
    }
    let (start, end) = if repeats(p) {
        let rule = parsed(p, "repeat");
        let start = opt(p, "date").unwrap_or(text(p, "created_at"));
        (start, rule["until"].as_str().map(str::to_string))
    } else {
        let Some(start) = opt(p, "date") else {
            return false;
        };
        (start, Some(opt(p, "end_date").unwrap_or(start).to_string()))
    };
    to.is_none_or(|t| start <= t) && from.is_none_or(|f| end.is_none_or(|e| e.as_str() >= f))
}

fn find(store: &mut impl Store, args: &Value) -> Res<(String, Row)> {
    let id = args["id"].as_str().ok_or("id is required.")?;
    store
        .rows("seeds")?
        .into_iter()
        .find(|(pk, _)| pk == id)
        .ok_or_else(|| format!("No item with id {id}; list_items gives the ids."))
}

/// Each seed's done rows as `(date, value)`.
fn done_by_seed(store: &mut impl Store) -> Res<HashMap<String, Vec<(String, f64)>>> {
    let mut out: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    for (pk, p) in store.rows("done")? {
        if let Some((seed, date)) = pk.split_once(PK_SEP) {
            let value = p["value"].as_f64().unwrap_or(0.0);
            out.entry(seed.into())
                .or_default()
                .push((date.into(), value));
        }
    }
    Ok(out)
}

/// The user's lists and tags as `(id, name)`, in their own order.
struct Names {
    lists: Vec<(String, String)>,
    tags: Vec<(String, String)>,
}

impl Names {
    fn load(store: &mut impl Store) -> Res<Self> {
        let mut load = |tbl: &str| -> Res<Vec<(String, String)>> {
            let mut rows = store.rows(tbl)?;
            rows.sort_by_key(|(_, p)| p["sort"].as_i64().unwrap_or(0));
            Ok(rows
                .into_iter()
                .map(|(id, p)| (id, text(&p, "name").to_string()))
                .collect())
        };
        Ok(Self {
            lists: load("lists")?,
            tags: load("tags")?,
        })
    }

    fn name_of<'a>(v: &'a [(String, String)], id: &str) -> Option<&'a str> {
        v.iter().find(|(i, _)| i == id).map(|(_, n)| n.as_str())
    }

    fn id_of(v: &[(String, String)], what: &str, name: &str) -> Res<String> {
        v.iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name.trim()))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| {
                let all: Vec<&str> = v.iter().map(|(_, n)| n.as_str()).collect();
                format!(
                    "No {what} named \"{name}\". The user's {what}s: {}.",
                    all.join(", ")
                )
            })
    }
}

fn kind_of(p: &Row) -> &'static str {
    if text(p, "track").is_empty() {
        "event"
    } else if repeats(p) {
        "habit"
    } else {
        "todo"
    }
}

fn repeats(p: &Row) -> bool {
    parsed(p, "repeat")["type"].as_str().unwrap_or("none") != "none"
}

fn target_of(p: &Row) -> f64 {
    let track = parsed(p, "track");
    if track["kind"] == "count" {
        track["target"].as_f64().unwrap_or(1.0)
    } else {
        1.0
    }
}

/// A text column, `""` when absent or null.
fn text<'a>(p: &'a Row, k: &str) -> &'a str {
    p.get(k).and_then(Value::as_str).unwrap_or("")
}

/// A nullable text column, `None` for null or `""`.
fn opt<'a>(p: &'a Row, k: &str) -> Option<&'a str> {
    Some(text(p, k)).filter(|v| !v.is_empty())
}

/// A JSON-in-text column, parsed; `Null` when empty or malformed.
fn parsed(p: &Row, k: &str) -> Value {
    serde_json::from_str(text(p, k)).unwrap_or(Value::Null)
}

fn row(v: Value) -> Row {
    match v {
        Value::Object(m) => m,
        _ => Row::new(),
    }
}

fn opt_date<'a>(args: &'a Value, k: &str) -> Res<Option<&'a str>> {
    match &args[k] {
        Value::Null => Ok(None),
        v => v
            .as_str()
            .filter(|d| is_date(d))
            .map(Some)
            .ok_or_else(|| format!("{k} must be a date, YYYY-MM-DD.")),
    }
}

fn nullable(v: &Value, k: &str, valid: fn(&str) -> bool, form: &str) -> Res<Value> {
    match v {
        Value::Null => Ok(Value::Null),
        Value::String(s) if valid(s) => Ok(v.clone()),
        _ => Err(format!("{k} must be {form}, or null.")),
    }
}

fn num(s: &str, max: u32) -> bool {
    s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok_and(|n| n <= max)
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && num(&s[..4], 9999)
        && num(&s[5..7], 12)
        && num(&s[8..], 31)
        && &s[5..7] != "00"
        && &s[8..] != "00"
}

fn is_time(s: &str) -> bool {
    s.len() == 5 && s.as_bytes()[2] == b':' && num(&s[..2], 23) && num(&s[3..], 59)
}

#[cfg(test)]
mod tests {
    use crate::test_store::{rpc, Mem};
    use serde_json::{json, Value};

    /// Calls a tool; returns its parsed JSON result, or its error text.
    fn tool(s: &mut Mem, name: &str, args: Value) -> Result<Value, String> {
        let r = rpc(s, "tools/call", json!({ "name": name, "arguments": args }));
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        if r["result"]["isError"] == true {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap())
        }
    }

    fn store_with_tags() -> Mem {
        let mut s = Mem::default();
        let put = |s: &mut Mem, tbl: &str, pk: &str, v: Value| {
            let Value::Object(m) = v else { unreachable!() };
            crate::Store::put(s, tbl, pk, m, false).unwrap();
        };
        put(
            &mut s,
            "tags",
            "t1",
            json!({ "name": "Work", "color": "blue", "icon": "work", "sort": 0, "keywords": "" }),
        );
        put(
            &mut s,
            "lists",
            "l1",
            json!({ "name": "Errands", "sort": 0 }),
        );
        s
    }

    /// The columns `src-tauri/src/sync.rs` `TABLES` lists for `seeds`; a
    /// payload missing one is skipped by `apply_one` on every device.
    const SEED_COLS: [&str; 16] = [
        "title",
        "notes",
        "color",
        "list",
        "tags",
        "important",
        "sort",
        "routine",
        "created_at",
        "date",
        "time",
        "end_date",
        "end_time",
        "repeat",
        "track",
        "reminders",
    ];

    #[test]
    fn create_writes_a_full_payload_and_lists_it_back() {
        let mut s = store_with_tags();
        let made = tool(
            &mut s,
            "create_item",
            json!({ "title": "Dentist", "kind": "event", "date": "2026-12-18", "time": "15:00",
                    "reminders": [60, 0, 60], "tags": ["work"], "list": "errands" }),
        )
        .unwrap();
        let id = made["id"].as_str().unwrap();
        let (payload, _) = &s.0[&("seeds".to_string(), id.to_string())];
        let mut keys: Vec<&str> = payload.keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut want = SEED_COLS.to_vec();
        want.sort_unstable();
        assert_eq!(keys, want);
        assert_eq!(payload["tags"], r#"["t1"]"#);
        assert_eq!(payload["reminders"], "[0,60]");
        assert_eq!(payload["track"], "");

        let listed = tool(
            &mut s,
            "list_items",
            json!({ "from": "2026-12-18", "to": "2026-12-18" }),
        )
        .unwrap();
        let item = &listed["items"][0];
        assert_eq!(
            (
                item["kind"].clone(),
                item["tags"].clone(),
                item["list"].clone()
            ),
            (json!("event"), json!(["Work"]), json!("Errands"))
        );
        assert_eq!(listed["tags"], json!(["Work"]));
        let outside = tool(&mut s, "list_items", json!({ "from": "2026-12-19" })).unwrap();
        assert_eq!(outside["items"], json!([]));
    }

    #[test]
    fn invalid_input_is_a_tool_error_the_model_can_read() {
        let mut s = store_with_tags();
        let err = |s: &mut Mem, args: Value| tool(s, "create_item", args).unwrap_err();
        assert!(err(
            &mut s,
            json!({ "title": "x", "kind": "habit", "date": "2026-12-18" })
        )
        .contains("repeat rule"));
        assert!(err(
            &mut s,
            json!({ "title": "x", "kind": "todo", "tags": ["Nope"] })
        )
        .contains("Work"));
        assert!(err(
            &mut s,
            json!({ "title": "x", "kind": "event", "date": "2026-13-01" })
        )
        .contains("YYYY-MM-DD"));
        assert!(err(
            &mut s,
            json!({ "title": "x", "kind": "todo", "time": "09:00" })
        )
        .contains("need a date"));
        assert!(err(&mut s, json!({ "title": "x", "kind": "event", "date": "2026-12-18", "repeat": { "type": "every", "n": 0, "unit": "day" } })).contains("repeat must be"));
        assert!(
            s.0.keys().all(|(tbl, _)| tbl != "seeds"),
            "nothing was written"
        );
        let r = rpc(&mut s, "tools/call", json!({ "name": "nope" }));
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn update_complete_and_delete() {
        let mut s = Mem::default();
        let todo = tool(
            &mut s,
            "create_item",
            json!({ "title": "Call mum", "kind": "todo", "date": "2026-12-18", "time": "10:00" }),
        )
        .unwrap();
        let id = todo["id"].as_str().unwrap();
        let moved = tool(
            &mut s,
            "update_item",
            json!({ "id": id, "time": null, "important": true }),
        )
        .unwrap();
        assert_eq!(
            (
                moved["time"].clone(),
                moved["important"].clone(),
                moved["title"].clone()
            ),
            (json!(null), json!(true), json!("Call mum"))
        );

        tool(&mut s, "complete_item", json!({ "id": id })).unwrap();
        assert_eq!(
            tool(&mut s, "list_items", json!({})).unwrap()["items"][0]["done"],
            true
        );
        tool(&mut s, "complete_item", json!({ "id": id, "done": false })).unwrap();
        assert_eq!(
            tool(&mut s, "list_items", json!({})).unwrap()["items"][0]["done"],
            false
        );

        let habit = tool(&mut s, "create_item", json!({ "title": "Water", "kind": "habit", "date": "2026-12-01", "target": 8, "unit": "glasses", "repeat": { "type": "every", "n": 1, "unit": "day" } })).unwrap();
        let hid = habit["id"].as_str().unwrap();
        assert!(tool(&mut s, "complete_item", json!({ "id": hid }))
            .unwrap_err()
            .contains("which day"));
        let ticked = tool(
            &mut s,
            "complete_item",
            json!({ "id": hid, "date": "2026-12-02" }),
        )
        .unwrap();
        assert_eq!(
            (ticked["value"].clone(), ticked["done"].clone()),
            (json!(8.0), json!(true))
        );
        let listed = tool(
            &mut s,
            "list_items",
            json!({ "kind": "habit", "from": "2026-12-02", "to": "2026-12-02" }),
        )
        .unwrap();
        assert_eq!(listed["items"][0]["doneDates"], json!(["2026-12-02"]));

        tool(&mut s, "delete_item", json!({ "id": id })).unwrap();
        let left = tool(&mut s, "list_items", json!({})).unwrap();
        assert_eq!(left["items"].as_array().unwrap().len(), 1);
        assert!(tool(&mut s, "delete_item", json!({ "id": id }))
            .unwrap_err()
            .contains("No item"));
    }

    #[test]
    fn a_repeating_series_is_in_range_until_it_ends() {
        let mut s = Mem::default();
        tool(&mut s, "create_item", json!({ "title": "Standup", "kind": "event", "date": "2026-01-05", "time": "09:30",
            "repeat": { "type": "every", "n": 1, "unit": "week", "days": [1, 3], "until": "2026-06-30" } })).unwrap();
        let count = |s: &mut Mem, from: &str| {
            tool(s, "list_items", json!({ "from": from, "to": "2026-12-31" })).unwrap()["items"]
                .as_array()
                .unwrap()
                .len()
        };
        assert_eq!(count(&mut s, "2026-03-01"), 1);
        assert_eq!(count(&mut s, "2026-07-01"), 0);
    }
}
