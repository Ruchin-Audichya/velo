# velo-cli

Scriptable WhatsApp CLI. One session per user lives in the daemon; the CLI
holds none — every command is a line-protocol request over the daemon
socket. When no daemon is listening the CLI starts one beside itself, the
same way the window does, so a first `velo-cli status` on a fresh
machine works without a separate launch.

The binary ships in the same archive as the window and the daemon, in the
`velo-cli` file beside `velo` and `velod`, so a release download
is enough to use it. To build it from source:

```bash
cargo build --release -p velo-cli
./target/release/velo-cli status
```

`velo-cli --help` is the command authority; what follows is how to
think about it, not a second copy of it.

## Contributor MCP profiles

See the [step-by-step setup guide](developer-mcp.md) for client configuration,
recording and replay, and the optional `--layout` check.

Run one of these commands as the stdio server in your MCP client.

```sh
velo-cli mcp --serve --profile qa
velo-cli mcp --serve --profile qa --gui
velo-cli mcp --serve --profile qa --app
velo-cli mcp --serve --profile developer
velo-cli mcp --serve --profile developer --live
```

Always specify the profile. Omitting it exposes the original WhatsApp tools,
including real sends and read receipts. Both contributor profiles exclude those
tools. Neither profile starts a daemon. Stop the server to discard its state.

Use `get_capabilities` to inspect the active profile and `get_runtime_info` for
the CLI version and platform. `run_mcp_self_test` checks the tool catalog.
`get_redacted_logs` and `get_recent_errors` return up to 32 calls or failures
from this MCP session. They record tool names and fixed error codes only.
Rejected protocol requests and personal application logs are excluded.

### Offline QA

On Windows, use `--app` for the desktop interface with dummy chats. See the
[chat controls walkthrough](developer-mcp.md#try-the-chat-controls-on-windows).
Use fake drafts because recordings include typed text.

The optional `--gui` flag adds a separate synthetic test window and also
enables the layout check. On Windows the client can request an image of that
window. Launch the desktop app with `--developer-mode` to reveal the setup
page. The flag grants no MCP permissions and normal launches hide the page.

Each process starts with a synthetic account, a conversation and an empty
group. The messages use the CLI wire types. The image is metadata only.
This tests fixture transitions without a GUI or a real download.

1. Call `get_test_state` and check that the image is unavailable locally.
2. Call `set_test_fault` with `fault` set to `offline` or `download_failed`.
3. Call `simulate_download` and check the error and unchanged media state.
4. Set the fault to `none` and retry. The image should now report
   `is_downloaded: true`. A cached image requires no simulated network access.
5. Call `reset_test_state` to restore the original fixture and clear both logs.

### Optional live diagnostics

Only use `--live` with the developer profile and a trusted local daemon.
It enables a read-only IPC handshake through `get_ipc_health`.
`get_connection_health` and `get_sync_diagnostics` report the connection
phase and whether the daemon is replaying history. They cannot measure
sync progress. `get_media_cache_stats` reports bytes across all accounts
sharing that cache. A connected AI host can receive these measurements.

Each check opens a fresh connection and waits up to three seconds. If a
timed-out worker is still blocked, subsequent probes return `probe_busy`.
Restart the MCP server if the daemon never responds.

## Connect Claude (MCP)

`velo-cli mcp --serve` runs Velo as an MCP server on stdin/stdout, the way
Claude in Chrome lets Claude use a browser. Its tools are `status`,
`list_chats`, `read_messages`, `search_messages`, `search_contacts`,
`send_message` and `mark_read`; each is this binary's own `--json` command run
as a child process, so a tool can do exactly what the command can. Register it
with Claude Code (Windows install path shown):

```bash
claude mcp add velo -- "%LOCALAPPDATA%\Programs\Velo\velo-cli.exe" mcp --serve
```

`send_message` really sends: the server's instructions tell the client to
confirm the recipient and text first, and Claude asks before each call.

## Output

Human tables by default. `--json` prints one envelope to stdout:

```json
{ "ok": true, "data": { } }
```

and errors to stderr as
`{"ok": false, "error": {"code": "...", "message": "..."}}` with a nonzero
exit. Every command, read or write, returns a DTO in `data`; no command
prints a human sentence in `--json`, and none exits zero after a failure.

Three commands write raw text rather than a DTO: `completion` (a shell
script), `mcp` (a usage spec) and `accounts use` (an `eval` line). They
refuse `--json`/`--events` with `output_mode_unsupported` and a nonzero
exit instead of putting non-JSON on stdout.

`--events` subscribes the connection to lifecycle events. `sync --follow`
prints one `DaemonEvent` per line as NDJSON and nothing else, so a follower
can parse every line it reads. Exit codes: `0` ok, `1` the command or the
API call failed, `2` invalid input or no daemon (and it could not be
started), `3` handshake rejected. Code `1` is the general failure: a daemon
refusal, an unsupported output mode, a local read-only violation, and
anything else the command could not carry out.

## Profiles

`profile get` queries the selected local account itself. Its explicit PN or LID
selects the same profile, with device suffixes removed before network queries.
Other contacts retain the requested user namespace. These network reads require
a connected account and remain available in read-only mode.

Text and JSON include the queried JID, PN/LID when known, username and verified
business name when returned. `pn_source` and `lid_source` distinguish `protocol`
from `session`, `local_mapping`, and `request`. A local mapping is prior knowledge,
not proof that the current query disclosed the counterpart. Missing identities
remain absent. `profile business` returns the same details with the verified name.

`picture_status` distinguishes `found`, `not_found`, `not_authorized`, `unchanged`,
and `unknown`. Only `not_found` prints `Photo: none`. Lookup failures fail the
command; they do not become an absent photo. A full lookup requests a fresh URL
without a conditional picture ID, independently of the GUI's avatar-byte cache.

## Safety

`--read-only` (or `VELO_READONLY=1`) refuses every mutating action
client-side *and* daemon-side: the daemon answers mutations with
`permission_denied` before touching the session. What counts as a mutation
is declared per request in `velo-wire`'s `ClientRequest::access`, which
is an exhaustive `match` — a new request does not compile until it says
whether it reads or writes, so a variant cannot be born permissive by
accident. Mutations need a connected account; reads work offline against
the local store.

`accounts add` and `accounts remove` run locally, before any handshake, so
the daemon never sees them; `--read-only` refuses both in the client with
`read_only_violation`. Without that the flag would still permit the one
command that deletes a profile's store.

## Accounts

A named profile has a separate daemon socket, lock, database and media cache.
Each daemon can hold several local WhatsApp accounts in that shared database. The daemon takes `--account <id>` (or `VELO_ACCOUNT`);
the CLI selects with the same flag or variable, and `--socket` overrides
both. `--account` wins over the environment.

`--local-account <positive-id>` selects the local account inside that daemon.
It also accepts `VELO_LOCAL_ACCOUNT`. Without it, the daemon chooses the
only account with a window, otherwise the only connected account, otherwise
the only available account. Multiple candidates at any step require an
explicit id. This choice is fixed for the connection, including event streams.

The CLI requires an account-selection acknowledgement before sending a
command. An older daemon that ignores the new hello fields is refused with
`account_selection_unsupported`. Existing wire clients that omit the new
fields retain their legacy-account behavior. No protocol or release version
changes are needed for this capability negotiation.

An id is validated, never sanitized: `[A-Za-z0-9][A-Za-z0-9_-]*`, and
anything else is refused with `invalid_account_id` (exit 2). Sanitizing
would map `wo/rk` onto `work` — two profiles converging on one store — and
the same value is echoed by `accounts use` into a shell, so it must not
carry a quote, a space or a `$` either.

`accounts list` shows the profiles on this machine and whether each daemon
is up; `eval $(velo-cli accounts use <id>)` selects one for the shell,
and `accounts use default` prints `unset VELO_ACCOUNT`. `accounts add
<id>` validates the id and starts that profile's daemon; `accounts remove
<id>` wipes the profile's store through its own daemon, deletes its media
cache and stops the process. Without an id everything is the default
profile on the historic paths, unchanged.

## Auth

`auth` prints the QR or the pairing code from the connection snapshot.
`auth --phone <number>` asks the primary device for a phone-number pairing
code and prints it with its deadline. `auth --logout` wipes local state so
the account can pair again.

## Pagination

`messages list --chat <jid>` walks back from the newest message. Pass
`--before <cursor>` to continue that walk: the cursor is the opaque
`next_cursor` the previous answer returned, not a message id. A message id
is a different string and does not parse back into the position the page
was read from, so replacing the cursor with one skips or repeats rows.
`--after <cursor>` walks *forward* from a position you already hold, oldest
first, which is the direction a sync loop needs, and takes the same opaque
cursor. The two are exclusive; a request carrying both is answered as the
forward page.

## Events

`sync` prints the current status and exits. `sync --follow` asks the daemon
for session events in its handshake and follows the stream as NDJSON.
Receipts, reactions and call stages have no event spelling — poll or re-list
for those. The follower skips lines it cannot parse; EOF ends it cleanly and
a transport error is reported with a nonzero exit.

## Examples

```bash
# Read-only agent pass: status, unread chats, recent messages as JSON.
velo-cli --read-only --json status
velo-cli --read-only --json chats list --limit 20
velo-cli --read-only --json messages list --chat 5511999999999@s.whatsapp.net

# Walk forward from a message you hold.
velo-cli messages list --chat 5511999999999@s.whatsapp.net --after 3EB0ABCD

# Send and poll.
velo-cli send text --to 5511999999999@s.whatsapp.net "oi" --reply-to 3EB0ABCD
velo-cli send text --to 5511999999999@s.whatsapp.net "oi" --enqueue
velo-cli poll list --chat 5511999999999@s.whatsapp.net
velo-cli poll vote --chat 5511999999999@s.whatsapp.net --poll 3EB0ABCD 0

# Pair by phone number instead of QR.
velo-cli auth --phone 5511999999999

# Answer a bot menu.
velo-cli send select --to 5511999999999@s.whatsapp.net --row-id row-1

# Groups, channels, history.
velo-cli groups create "almoço" --participant 5511999999999
velo-cli groups invite --jid 1234567890@g.us
velo-cli channels join --jid 123@newsletter
velo-cli history coverage
velo-cli history backfill 5511999999999@s.whatsapp.net

# Accounts.
velo-cli accounts add work
eval $(velo-cli accounts use work)
velo-cli accounts remove work

# Completions and agent interfaces.
velo-cli completion --shell bash >> ~/.bashrc
velo-cli mcp   # usage-spec KDL for MCP hosts
```

## Limits worth knowing

- Poll counts hold the votes this device has received. A vote cast before the
  device was linked, or before a version that keeps votes, is not among them
  unless a history sync brings it.
- `history backfill` asks the primary phone for older messages through
  PDO, then re-reads the local store. A phone that refuses the request is
  not fatal; what it warms is what already exists here.
- `calls list` covers the daemon's lifetime; calls are live state, not rows
  in the store.
- There is no `velod-headless` without the VoIP stack yet. Calls,
  cameras and the codec rest on the library's `voip` feature, which cargo
  selects per target rather than per dependency, so a crate feature cannot
  turn it off for the daemon while the page build keeps `voip-mlow`. The
  `--headless` flag means "no system tray", not "no video plane".
