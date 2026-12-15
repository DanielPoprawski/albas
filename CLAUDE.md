# CLAUDE.md

Albas: Tauri v2 desktop + Android to-do/calendar/habit app. Local-first — SQLite on device is truth,
fully offline. React + TS + Tailwind v4 (`src/`); Rust (`src-tauri/src/`, commands in `lib.rs`);
`sync-server/` (axum row store, own README); `web/` (Bun sign-in site, own `web/CLAUDE.md`); `mcp/` (AI-assistant
MCP tools, embedded by the server's `/mcp` and the desktop's `albas mcp`). `README.md`
has the module layout and known gaps. **Data is live and personal — every schema change ships with a
migration.** Client: `db.rs` `open()` steps `user_version`; add `if version < N { ALTER … }` for existing
DBs and keep `SCHEMA` at the current shape so a fresh DB skips it (new tables = `CREATE TABLE IF NOT
EXISTS`, replay-safe). Server: `ensure_column()` in `schema.rs` `init_db`. Never drop or rename a column
or table without a data-preserving path, and never leave old rows unreadable.

**The codebase is already too big for what it does.** Every change should hold the line or shrink it:
prefer the simplest component, module, and architecture that works, cut corners where the cost is
only theoretical, don't add an abstraction/type/helper for one caller, and delete what a change makes
unnecessary. A new file or dependency needs a reason a smaller edit couldn't cover.

## Commands (package manager is **bun**)
- `bun run tauri dev` = desktop dev. `bun run build` is **frontend only**; `bun run app:desktop` builds
  the Tauri binary and installs it to `~/.local/bin/albas` (the launcher's Exec target — never point it
  into `target/`). Confusing these is why rebuilds appear to do nothing. `bun run clean` wipes caches.
- `bun run app:android` is the **only** Android command: signed release, build + install + launch.
  `tauri android dev` and the debug/`.dev` build are deliberately off the menu (separate app id =
  separate DB = always signed out); `--debug --apk` by hand only for WebView devtools.
- `bun run version:set <x.y.z>`: `package.json` is the single version source; never hand-edit
  `tauri.properties` (versionCode is Android-monotonic).
- Gate before pushing (CI runs the same): `bun run lint && bun run typecheck && bun run version:check &&
  bun run audit:css && bun run knip && bun run build`, then in `src-tauri/`, `sync-server/` and `mcp/`:
  `cargo fmt --check && cargo check --message-format=short && cargo clippy --all-targets -- -D warnings &&
  cargo test -q`. Lint is Biome with the formatter on (2-space, single quotes, 120 cols; `useButtonType` is
  on — every `<button>` says `type`). Server image: `sync-server/scripts/publish.sh`.
- **App id + signing key = identity.** `tauri.properties` must live in `gen/android/app/`.
  `tauri.conf.json` is strict JSON — a `//` comment gives "key must be a string"; its `security.csp` is
  set, read it before adding an asset source. `compileSdk = 36` (targetSdk 34) and AGP 8.7.3 in both
  `build.gradle.kts` files are load-bearing for the barcode scanner's CameraX. Don't "tidy" them.

## Data & sync invariants
- **Synced column = 5 touches**: `db.rs` (`SCHEMA_V10` + `user_version` migration), `src-tauri/src/sync.rs`
  `TABLES`, `sharedLogic.ts` (+ `persistence.ts` both branches and `src/ipc.ts`), and `mcp/src/tools.rs`
  (`create_item`'s defaults + `SEED_COLS`: a payload missing a column is skipped by `apply_one` on every
  device). Mismatch = silent no-sync.
  Synced tables are `seeds`, `done` (pk `seed_id,date`), `lists`, `tags`; the pre-v10 tables (`habits`,
  `events`, `tasks`, `periods`, `categories`, `habit_completions`) still exist in old files, unread, and
  `sync.rs` `LEGACY_TABLES` swallows their server rows. **One entity, `Seed`** (`src/types.ts`): `track`
  null = event, else doable; `repeat.type` none = one-off; `seedLogic.ts` is the one recurrence/streak/label
  engine and the views are filters (`isTask`/`isHabit`/dated). `seed.list` is a list id ('' = unfiled),
  `seed.tags` are ordered tag ids and the **last** one drives colour and icon; `color` null = inherit
  (`seed.color ?? lastTag.color ?? 'grey'`). `sort`/`routine` are habit-only, `habitsLayout` a synced
  setting. A new column on a shipped sync-server table needs an `ensure_column()` call in `schema.rs`
  `init_db`, not just `SCHEMA`.
- Server stores opaque `(account, table, pk) → payload`, never parses it. Two clocks: `updated_at`
  (device, last-write-wins per row) and `seq` (server, resume point). `__`-prefixed settings are local
  only. Sharing is read-only and all-or-nothing (a `shares` row is the grant), cached in `shared_rows`,
  ids `${owner}:${pk}` (a shared seed's `list` and `tags` are namespaced too); a `grantRev` bump forces
  a full snapshot.
- One origin `albas.danni-dev.com`; changing it invalidates all passkeys. `src/syncServer.ts` (no
  `/sync`) and `sync.rs` `DEFAULT_URL` (with `/sync`) move together; add the old URL to `db.rs`
  `SUPERSEDED_URLS` first, since a stored `__sync_url` beats the default. Blank Settings URL = default,
  never localhost. nginx strips `/api` via the trailing slash in `proxy_pass`.
- **All Tauri IPC goes through `src/ipc.ts`**; never call `invoke` elsewhere. Web portal HTTP goes
  through `web/src/lib/api.ts` `request()`. Auth validation constants live in `shared/authRules.ts`.

## Auth invariants
- Username + password is the mandatory first credential and runs in-app (`PasswordForm` →
  `usePasswordSignIn` → Rust `account_*_password` → `adopt_session`). Passkeys and TOTP come after.
- **The WebView never fetches the server** — no CORS for it; WebKit reports the blocked preflight
  as `TypeError: Load failed`. Every `src/authMethods/*` call goes through `apiRequest()` → Rust `sync_api`.
  (Only `/mcp` and the public OAuth routes answer CORS, for browser-based MCP clients.)
- **All WebAuthn happens in the system browser** (`web/`); the app holds none. It is the secondary path:
  nonce + poll handoff (`app_session.rs`, `useBrowserSignIn`) with a 4-char code, not a deep link. The
  nonce rides in the URL **fragment** (`#app_session=`/`#linked=`) so it never hits an access log.
  Cross-device QR reuses `app_sessions`; the scanner plugin is Android only.
- Google OAuth is server-side (`google.rs`); env vars all-or-nothing. **A name match never adopts an
  account.** The `state` cookie must match the query param before the pending map is read.
- Bearer tokens: 90-day sliding idle expiry; desktop keeps it in the OS keyring (`token_store.rs`),
  mobile in SQLite — read via `token_store::get`. `__sync_token` is only a `"1"`/`""` presence marker.
- **AI assistants** (MCP): `mcp/` holds the tools, over sync payload rows behind a 2-method `Store`; the
  server's `mcp.rs` (the one place it parses payloads) and the desktop's `src-tauri/src/mcp.rs` (stdio,
  `albas mcp`) only supply rows. Remote sign-in is OAuth (`oauth.rs`: DCR + PKCE, consent at `web/`
  `/authorize`); its tokens are `tokens.scope = 'mcp'`, which `account_for_token` refuses everywhere but
  `/mcp`. A running app reloads `albas mcp`'s writes on focus via `db::external_changes`.
- TOTP secrets are AES-256-GCM under `ALBAS_SYNC_KEK` (unset = enroll 503s); codes single-use per
  step; ten failures lock the credential 15 min (`423`), distinct from rate limiting (`429`).

## Frontend rules
- State: `src/context/{Settings,Ui,Data}Context.tsx` behind `useApp()` (merged) or the narrow
  `useSettings/useUi/useData`; `appearance.ts` stamps theme/font/layout as inline vars on `<html>`,
  mirrored to `localStorage` for `index.html`'s pre-paint. `persistence.ts` = SQLite, or a
  `localStorage` blob under `bun run dev`.
- Never hardcode hex — use the `--t-*` tokens in `App.css` (`:root` + a full `[data-theme='dark']`
  restatement; `@theme inline` re-exports them as `bg-accent`/`text-ink`/`border-line`/…). Text on the
  accent is `text-on-accent`, never `text-white`. Item colours are `ColorKey`s (12 keys, `src/types.ts`)
  painted through `src/colors.ts` `COLOR_CLASSES[key]` literal classes over the `--t-c-<key>{,-tint,-line,-ink}`
  token families; `ink`/`paper` swap sides on dark. `bun run audit:css` enforces: every key has its
  tokens in both themes, no `#hex` in TSX, no dead App.css class, every utility resolves to a `@theme` key
  (an unknown one compiles to *nothing*), no `@media (max-width…)` in App.css (phone layout is `max-md:`,
  768px = `useMedia.ts`), and inline `style={}` only for runtime data with a `// dynamic:` comment within
  the 3 lines above.
- App.css order: tokens → `@theme` → `@utility`s → `@layer base` (`* { font-family }` must be here) →
  unlayered resets → `@layer components` (multi-file classes only) → keyframes. Component classes lose
  to utilities on the same element. Reuse `components/ui/` (no barrel) and `forms/shared.tsx` before
  inlining; recipes are `@utility` blocks (`micro-label`, `panel`, `icon-btn`, `field-input`, `chip`, …).
- **Where classes live**: a Tailwind combination that recurs across files (radius, font stacks, panel
  chrome, …) goes in `App.css` as a `@utility` recipe or `@layer base` rule — not repeated inline. Anything
  local to one element stays as inline Tailwind on that element. No raw CSS (`style={}`, per-component
  stylesheets) beyond the `// dynamic:` exception. Don't lift `className` strings into `const`s; if a set
  of classes must be shared, express the variation as a small JS map (`variant → classes`), and only when
  the string would otherwise sit far from its element or is reused 5+ times — otherwise keep the literal.
- **Scale classes, never typed values**: sizes come from a fixed scale, not from `-[0.875rem]`/`-[12px]`
  brackets or raw CSS lengths; that is what keeps the app consistent. Everything is rem-based because
  Settings › Text size scales `html` font-size.
  - Spacing (padding, margin, gap): steps `0.5 1 2 3 4 6` (2/4/8/12/16/24px), or the aliases
    `xs`/`base`/`sm`/`md` that equal them. No `1.5`, `2.5`, `5`, `8`. List rows are `px-3 py-2`.
  - Text: `text-micro` (badges, weekday initials), `text-xs` (metadata, dates, hints), `text-sm` (body,
    row titles, inputs), `text-base` (card/dialog titles), `text-h1` (screen titles).
  - Icons (`components/ui/icon.tsx`, Material Symbols ligatures): `size="micro|base|primary"` = inline /
    control / nav.
  - Exceptions, each a value the scale can't express: 1–2px hairlines, calendar geometry (`@theme`
    `--spacing-hour-h/gutter-w/lane-h/lane-row`), widths/heights of fixed components, and offsets that
    align with another element (e.g. `HabitDrawer`'s `pl-[3.375rem]`). Need a new size? Add a `@theme` token.
  - Radius 0, no focus outlines, by design. `min-h-0` on every `flex flex-col` ancestor of `HourGrid`.
- Creating things goes through `createItem.ts` `buildCreate()` (`QuickAddField`, calendar clicks, Ctrl+N);
  the Add modal has no type switch — a doable checkbox beside the title and one options list
  (`addModal/catalog.ts` `OPTIONS` with `when` predicates) cover events, to-dos and habits.
  **Leaving a modal saves it**: the Radix `Dialog`'s `onOpenChange` (Escape/scrim/Android back) and × route to `commit()`; only
  Cancel discards. `nlDate.ts` = casual chrono in titles, strict day-first in `DateField`. Shortcuts +
  their Settings list = `shortcuts.ts` `SHORTCUTS`.
