#     ___     ____
#    /   |   / / /_  ____ ______
#   / /| |  / / __ \/ __ `/ ___/
#  / ___ | / / /_/ / /_/ (__  )
# /_/  |_|/_/_.___/\__,_/____/
#
**The ultimate productivity suite** — for managing your schedule, keeping track of chores
and errands, and building your habits.

Albas is a **local-first** desktop and Android app. SQLite on the device is the source of
truth: every edit is made offline, nothing needs a network, and an optional self-hosted sync
server exists only to reconcile your devices with each other. No account is required to use
it, and no data leaves the machine unless you set sync up yourself.

---

## What's in it

- **Calendar** — month, week and day views, built as a custom grid rather than a calendar
  library. Multi-day seeds render as lanes across the month; the phone grid is swipeable.
- **One entity, "seeds"** — events, to-dos and habits are one row with two switches: *doable*
  (can be ticked off) and *repeating*. A dated to-do sits on the calendar with a checkbox; a
  repeating doable one is a habit (fixed cadence, "every N days from when I last did it", or a
  weekly/monthly quota) with streaks. Lists are folders, tags carry a colour and an icon, and a
  seed paints from its own colour, else its last tag's.
- **Read-only sharing** — expose everything to another account, one-way.
- **Two themes** — light and dark, with everything driven by design tokens.
- **Reminders**, first-day-of-week, ICS import, and an offline-capable Android build.

## Install

Desktop bundles are produced by `bun run tauri build` and land in
`src-tauri/target/release/bundle/` as `.deb`, `.rpm` and `.AppImage`. If you run from a
checkout, `bun run app:desktop` builds and then installs the raw binary to
`~/.local/bin/albas` — point your `.desktop` entry there rather than into
`src-tauri/target/`, so `bun run clean` can wipe build caches without breaking the
launcher.

Android is a signed APK — see [Building](#building) below.

## Developing

```bash
bun install
bun run tauri dev
```

The NVIDIA/Wayland WebKit workaround (`__NV_DISABLE_EXPLICIT_SYNC=1` — works around a WebKitGTK/Hyprland
explicit-sync mismatch that otherwise kills the window with Error 71, while keeping the fast DMA-BUF
compositing path; `WEBKIT_DISABLE_DMABUF_RENDERER=1` also fixes the crash but forces a slow copy-based
render path (~4x the UI-process CPU) and visibly jitters, `WEBKIT_DISABLE_COMPOSITING_MODE` forces
software rendering at ~10 fps, `GDK_BACKEND=x11` blanks) is baked
into the `tauri` script, so there is nothing to remember on Linux.

### Which command does what

This trips people up, so it is worth being explicit — **`bun run build` does not build the
app**:

| Command | What it actually does |
|---|---|
| `bun run dev` | Vite only, on `localhost:1420`. No Rust, no SQLite, no sync — persistence falls back to a `localStorage` blob. Fine for pure UI work, misleading for anything else. |
| `bun run tauri dev` | The real desktop app, Rust included. |
| `bun run build` | `tsc && vite build`. The **frontend bundle only**. Does not touch the desktop binary. |
| `bun run typecheck` | `tsc --noEmit` for the app and the web portal. |
| `bun run tauri build` | Builds `src-tauri/target/release/albas` plus the deb/rpm bundles. |
| `bun run app:desktop` | `tauri build --no-bundle`, then installs the binary to `~/.local/bin/albas`. **This** is what updates an installed desktop app. The bundles are skipped: this is an Arch machine and the install copies the raw binary anyway. |
| `bun run app:android` | A standalone signed release APK, **and installs it** on the connected device, **and launches it**. The only Android command; there is no debug/`.dev` variant on the menu. |
| `scripts/dev.sh` | A `gum` menu over all of the above (plus the sync-server commands). |
| `bun run clean` | Deletes the rebuildable build caches (debug and unused-Android cargo targets, Gradle output, `sync-server/target`) — tens of GB. Keeps `release/` and the aarch64 Android target so the next real build stays fast. |
| `sync-server/scripts/publish.sh` | Builds the sync-server Docker image (amd64), pushes it to GHCR, rebuilds the web sign-in site, then SSHes into the server to upload `web/dist/` and pull + restart the stack (expect one passkey prompt). `--build-only` skips the deploy. |

### Building

```bash
# Desktop
bun run app:desktop

# Android: build the signed release APK and install it on the connected device
bun run app:android
```

`tauri android build` on its own only *compiles* — unlike `android dev`, it has no
install step — so `app:android` chains `adb install -r` and then `adb shell am start` after
it. Same signing key and applicationId means that's an in-place upgrade: the app's database
survives.

Android development is release builds only: a debug build would install as a **separate app**
(`dev.daniel_p.albas.dev`, its own database) that starts signed out, which made it more
friction than it was worth. The build type still exists in `build.gradle.kts` — run
`bun run tauri android build --debug --apk --target aarch64` by hand on the rare occasion you
want WebView devtools, which are on for debug builds only. App id plus signing key is the app's
identity on the device, and a Tauri quirk means `android dev` installs the suffixed app but
launches the unsuffixed one — another reason it is off the menu.

### Versioning

**`package.json` is the single source of truth.** Everything else is derived:

```bash
bun run version:set 1.9.0   # rewrites tauri.conf.json, Cargo.toml, Cargo.lock,
                            # and the Android versionName; bumps versionCode
bun run version:check       # fails if they have drifted apart
git tag v1.9.0
```

Never hand-edit `src-tauri/gen/android/app/tauri.properties` — `versionCode` is monotonic and
Android refuses an install whose code is not greater than the installed one.

`sync-server/` is versioned **independently** (`0.2.0`). It is a separately deployed artifact
whose wire protocol is backward-compatible by design, so a server rebuild does not imply an
app release.

## Architecture

```
React + TypeScript + Tailwind v4          src/
        │  Tauri IPC (invoke)
        ▼
Rust: commands, SQLite, sync client        src-tauri/src/
        │  HTTPS, bearer token
        ▼
albas-sync: opaque row store               sync-server/
```

- **The device owns the data.** SQLite is authoritative; the app is fully functional with the
  server switched off or unreachable.
- **The server is a dumb row store.** It holds opaque `(account, table, primary key) → payload`
  rows with a timestamp and a tombstone flag, and never parses a to-do or an event — which is
  why adding a column to the app almost never requires redeploying it.
- **Two clocks, deliberately.** `updated_at` comes from the writing device and decides *who
  wins* (last-write-wins, per row). `seq` is server-assigned and monotonic and decides *what a
  device hasn't seen*. A skewed device clock therefore can never make another device skip a row.

### Module map

- `src/context/` — `SettingsContext`, `UiContext`, `DataContext` composed behind `useApp()` (or the
  narrow `useSettings`/`useUi`/`useData`); `appearance.ts` stamps theme/font/layout on `<html>`,
  `seedLogic.ts` is the one recurrence/streak/label engine. `persistence.ts` chooses SQLite (Tauri) or a
  `localStorage` blob (`bun run dev`); `ipc.ts` is the only Tauri `invoke` surface.
- `src/components/` — `calendar/` (month/week/day views, hour grid), `todo/`, `habits/`, `forms/`
  (`shared.tsx` primitives, repeat/date fields), `addModal/` (the one create/edit modal over `catalog.ts`),
  `sidebar/` (lists and tags with visibility toggles),
  `settings/` (one file per card), `auth/` (password form, browser handoff, QR), `ui/` (small
  primitives, no barrel).
- `src/authMethods/` — password, passkey, TOTP cards; `registry.ts` lists them. `shared/authRules.ts`
  holds the validation constants both apps use.
- `src-tauri/src/` — `lib.rs` (commands), `db.rs` (SQLite), `sync.rs` (sync client), `account.rs`
  (auth), `token_store.rs` (OS keyring on desktop).
- `sync-server/src/` — `main.rs` (router, `*_db` helpers), `schema.rs`, `sync.rs`, `shares.rs`,
  `tokens.rs`, `account.rs`, `passkey.rs`, `password.rs`, `totp.rs`, `google.rs`, `app_session.rs`,
  `lockout.rs`, `admin.rs`, `tests.rs`.
- `web/src/` — `App.tsx` (screen router), `components/auth/` (incl. `Authorize.tsx`, the assistant consent
  page), `lib/api.ts`, `lib/webauthn.ts`.
- `mcp/` — the MCP tools AI assistants use (`list_items`, `create_item`, `update_item`, `complete_item`,
  `delete_item`), shared by the server's `/mcp` (`mcp.rs`, `oauth.rs`) and the desktop's `albas mcp`
  (`src-tauri/src/mcp.rs`).

`CLAUDE.md` is the short list of rules that are load-bearing and easy to break by accident.

## Connect an AI assistant

Albas speaks [MCP](https://modelcontextprotocol.io), so Claude, Gemini or any other MCP client can list,
add, change, tick off and delete your events, to-dos and habits, with reminders.

- **Remote, with a sync account** (Claude on web, phone or desktop; anything that takes a URL): add a custom
  connector with the URL `https://albas.danni-dev.com/api/mcp`. The client sends you to the sign-in site,
  you approve it, and it shows up as `MCP: <client>` under Settings › Sessions, where it can be revoked.
  Its token works on `/mcp` only. Changes reach a device on its next sync, which happens whenever Albas
  is opened or regains focus.
- **Local, no account** (desktop only, Linux release builds): the app binary is also a stdio MCP server
  over this machine's database. With the app installed by `bun run app:desktop`:

  ```bash
  claude mcp add albas -- ~/.local/bin/albas mcp           # Claude Code
  ```

  ```json
  { "mcpServers": { "albas": { "command": "/home/you/.local/bin/albas", "args": ["mcp"] } } }
  ```

  (the second is Claude Desktop's `claude_desktop_config.json` and Gemini CLI's
  `~/.gemini/settings.json`). A running app picks the changes up when its window regains focus, and its
  next sync carries them to your other devices.

A reminder added this way only fires on a device that has synced it: Android sets its alarms when the
app runs, so open Albas once after asking a phone assistant for a reminder.

## How it's hosted

The sync server runs in Docker on a home VM, behind nginx with a Let's Encrypt certificate,
at **`albas.danni-dev.com`**. One origin serves everything: the JSON API under `/api`,
Android's Digital Asset Links at the domain root, and the web console at `/`. Images are
published to
`ghcr.io/danielpoprawski/albas-sync` by `sync-server/scripts/publish.sh` (a local amd64
build and push) — so the host needs neither a clone nor a Rust toolchain. A manual-dispatch
GitHub Actions workflow remains for the occasional multi-arch build, should the image ever
need to run on an ARM box or a Pi.

Deploying an update is:

```bash
docker compose pull && docker compose up -d
```

**Back up the `albas-sync-data` volume.** It holds `/data/albas-sync.db`, which is the only
state the server has. Use `sqlite3 .backup` rather than `cp` — the database is in WAL mode
and a raw copy can miss committed data.

**The host is a security boundary, not just an address.** A passkey is bound to a *relying
party ID*, which the server derives from the host in `ALBAS_SYNC_ORIGIN` — and an
authenticator will only release that credential to a page or app proving it speaks for that
host or a parent of it. Albas therefore claims `albas.danni-dev.com` and deliberately **not**
the `danni-dev.com` apex: the apex also carries unrelated services, and an apex RP ID would
make an Albas passkey offerable to all of them. It also means the domain cannot be changed
without invalidating every passkey, and that three files must move together when it is:
`src/syncServer.ts`, `src-tauri/src/sync.rs`, and the Android `asset_statements` string.

Full protocol, account, sharing and deployment docs: [`sync-server/README.md`](sync-server/README.md).

### Why a monorepo, and why the server host has no clone

The app and the server live in one repository. The server already has an independent release
pipeline from inside it (`sync-server/scripts/publish.sh`, versioned by its own
`Cargo.toml`), so splitting buys nothing operationally — while
the sync client's table spec (`src-tauri/src/sync.rs`) and the server's share groups are
co-designed and must agree, which would turn a one-line protocol change into a two-repository
dance.

The machine running the server needs exactly `docker-compose.yml`, a `.env`, and the nginx
configs. Everything else arrives as a published image. A checkout there would be a second
source of truth that silently drifts from what is actually deployed.

## Security and privacy, honestly

- An account starts with a **username and password** (Argon2id on the server). From there you
  can add a **passkey** — a security key, fingerprint or face unlock, whose private key never
  leaves your authenticator — and an **authenticator app** as a second factor for the
  password. Passkeys are added from the web sign-in page; the app itself holds no WebAuthn
  code.
- A signed-in phone can approve a sign-in on your desktop (and the reverse) by scanning a
  **QR code** — Settings → Session on either side. Codes last five minutes and work once.
- Each signed-in device gets its own **bearer token**. The token *is* the identity, so it must
  never travel over plain HTTP — hence the TLS reverse proxy being mandatory rather than
  optional.
- **Payloads are stored as plaintext JSON.** "The server never parses your data" is a
  *layering* claim, not a confidentiality one: whoever has root on the host can read every
  event title and task. That is a deliberate, current trade-off — it is what makes an admin
  view possible — and it is worth knowing before putting anything confidential in.

## Roadmap

- [x] Local-first calendar, to-dos, habits
- [x] Multi-account sync server with passkeys and read-only sharing
- [x] One unified version number across every artifact
- [x] Consolidate onto a single origin serving both the API and the web UI *(client + configs done; DNS pending)*
- [x] Server administration — accounts, invites, device tokens, shares *(the planned web admin console was replaced by the `albas-sync admin` CLI, 2026-09; see `sync-server/README.md`, "Admin CLI")*
- [x] Rate limiting and per-credential lockout on the server
- [x] Backups — a Litestream sidecar replicating to a local directory (`sync-server/litestream.yml`);
      no off-site replica yet
- [ ] Encryption at rest (TOTP secrets already are; payloads are not), and eventually end-to-end
      encryption

### Known gaps

- Reminders fire at the item's `time` (09:00 when unset) minus the lead. Android hands them to the OS
  as exact alarms (`src/notifications.ts`), set while the app runs: a reboot or force-stop drops them
  until the app is next opened, and a reminder that arrives by sync is set only then too. Desktop
  reminds only while the app is open, on a five-minute poll — so up to five minutes late.
- Settings' display name is read-only.
- `Seed` has no `location`; the modal stores it as a `Location: …` first paragraph of the notes
  and `splitLocation()` reads it back on edit. Starter lists seed only on a fresh, signed-out install.
- Push 2FA is wanted but unbuilt (device registration, a push channel, pending state).
- Linking an existing account to Google needs an authenticated Settings action.
- A database below schema v10 (Albas before 1.11, September 2026) is refused with a message: the migration
  ladder was retired in 1.14, so such a file must be opened with 1.13 once first.
- Server limits: unbounded tombstones, in-memory ceremony maps (`passkey::Pending`,
  `google::Pending`; `app_sessions` is capped at 1000), a single `Mutex<Connection>`.
- Direction: local-only stays free and complete offline; sync is the paid part. Payloads are
  plaintext for now.

**On encryption:** end-to-end encryption and an admin console that can read payloads are
mutually exclusive — that is the definition, not an implementation detail. The intended path
is encryption at rest with a server-held key first (which stops a stolen disk or backup
without stopping the console), and a deliberate decision about true E2E later, since it also
breaks read-only sharing and needs a key-recovery story.
