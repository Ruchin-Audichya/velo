# Test Velo with an AI coding assistant

Start with **Offline QA**. You can try a broken download and watch it recover without signing into WhatsApp. You need a copy of Velo that includes the contributor tools. You can do the first test without an AI app.

MCP means Model Context Protocol. It lets an AI app ask a small program on your computer to perform specific tasks. Here that program is `velo-cli`. QA means checking that something behaves as expected. In offline QA, the program keeps a pretend conversation in memory. You see the results in your AI app or terminal. No chat window opens.

**Keep the profile in every command.** Running `velo-cli mcp --serve` alone opens the original WhatsApp tools, which can read personal conversations and send real messages. Stop if you see `send_message` or `read_messages`.

## 1. Find the right files

Use a trusted build from the project or your own reviewed branch. If testing a proposed fix, keep the original and changed builds in separate folders. Record the commit and build link for each one.

On Windows, extract the entire ZIP. Keep these files together.

| File | What it does |
| --- | --- |
| `velo-cli.exe` | Answers requests from your AI app. This is the file to select. |
| `velo.exe` | Opens the desktop app. The optional layout check uses this file too. |
| `velod.exe` | Runs the background service for the real app. Offline QA does not need it. |

Open the extracted folder in File Explorer. Click the address bar, type `powershell` and press Enter. Run these lines separately.

```powershell
(Resolve-Path .\velo-cli.exe).Path
.\velo-cli.exe mcp --help
```

Save the path from the first command. The second should list `--profile`, `--live` and `--layout`. If an option is missing, check which build you downloaded.

On macOS or Linux, open Terminal. If the CLI is installed on your path, run `command -v velo-cli` and then `velo-cli mcp --help`. Otherwise open the folder containing the executable and use `./velo-cli mcp --help`. Use the full path to that executable in the setup below. On macOS the executable can be inside the app bundle. In Finder, choose Show Package Contents and look in Contents/MacOS.

## 2. Pick what your assistant can do

| Choice in Settings | Arguments after the executable | What it can see |
| --- | --- | --- |
| Offline QA | `mcp --serve --profile qa` | Fake messages and simulated downloads |
| Layout tests | `mcp --serve --profile qa --layout` | Offline QA plus calculated message widths |
| Test window | `mcp --serve --profile qa --gui` | Layout tests plus a synthetic window and Windows screenshots |
| Windows app | `mcp --serve --profile qa --app` | Real Velo window with offline chats and isolated tray tests |
| Diagnostics | `mcp --serve --profile developer` | CLI version and activity in this tool session |
| Live diagnostics | `mcp --serve --profile developer --live` | Also checks a running daemon and reports connection state and shared cache size |

Only choose live diagnostics if you are comfortable sharing those measurements with your AI provider. The contributor profiles exclude personal messaging tools. Other permissions you give your coding assistant, such as terminal access, are separate.

Offline QA, Layout tests and Test window never connect to a daemon, read your account or use the network. You do not need a WhatsApp account, a QR code or a running `velod`. Fake chats, downloads and recordings stay in memory in that server process and are discarded when it stops. Diagnostics without `--live` also stay local and read only that tool session. Live diagnostics is the only profile that contacts Velo's daemon, and only when you pass `--live`. It is read-only and returns only the summaries listed below.

### Show Developer Tools in Velo

This optional step opens the normal desktop app. Skip it if you just want to use the CLI without opening your account.

1. Quit Velo completely, including any copy running in the system tray.
2. From the extracted folder run `.\velo.exe --developer-mode` in PowerShell. On macOS or Linux run `./velo --developer-mode` from the folder containing the desktop executable.
3. Open **Settings > Developer Tools** or search Settings for MCP. Choose Copy guide to paste this manual into a text editor. Copy JSON gives you the configuration for one mode. A temporary notice confirms each copy.
4. Quit and launch normally to hide the page and its search result again.

The launch flag only controls visibility of Settings > Developer Tools in the desktop app. It does not grant MCP permissions, enable live diagnostics or change the CLI behavior. Normal launches hide the page again. The CLI profiles work whether or not Velo is running. The CLI found message checks whether the file exists beside Velo. Your AI app controls the running server.

## 3. Connect one AI app

Skip to section 5 for a manual test. Otherwise follow just the instructions for your app. You do not have to leave a second terminal running. Your assistant starts the program and talks to it over a private input and output stream called stdio.

When the MCP process exits, the session ends and its in-memory QA data is discarded. In a manual terminal, press Ctrl+C to stop it. In an AI app, stop or disable the server, or close the app. Any preview window closes with the process.

The examples use `D:\velo-windows-release\velo-cli.exe`. Replace that with the path from step 1. Keep the quotes around paths with spaces. Run setup commands in a normal terminal in your project folder. Use a new name if you already have a server called `velo-qa`.

### Codex

With the [Codex CLI](https://github.com/openai/codex) installed, run:

```powershell
codex mcp add velo-qa -- "D:\velo-windows-release\velo-cli.exe" mcp --serve --profile qa
codex mcp list
```

For a Codex environment that uses a configuration file, the equivalent entry in `~/.codex/config.toml` is below. Pick one setup method. Do not add the same entry twice.

```toml
[mcp_servers.velo-qa]
command = 'D:\velo-windows-release\velo-cli.exe'
args = ["mcp", "--serve", "--profile", "qa"]
```

On macOS or Linux, for example, substitute the path you found earlier.

```sh
codex mcp add velo-qa -- "/home/alex/bin/velo-cli" mcp --serve --profile qa
```

To use the interactive preview in the Codex desktop app, add a custom server in Settings. The exact steps are under Try the interactive preview with Codex in section 6.

### Claude Code

Use the [Claude Code local server setup](https://code.claude.com/docs/en/mcp).

```powershell
claude mcp add --transport stdio velo-qa -- "D:\velo-windows-release\velo-cli.exe" mcp --serve --profile qa
claude mcp list
```

### OpenCode

For [OpenCode versions with local command registration](https://opencode.ai/docs/mcp-servers/), run:

```powershell
opencode mcp add velo-qa -- "D:\velo-windows-release\velo-cli.exe" mcp --serve --profile qa
opencode mcp list
```

If your version opens a setup wizard, choose a local server. Enter the full executable path as the command and the four arguments separately.

### Cursor, Gemini CLI and other apps that accept mcpServers

For [Cursor](https://cursor.com/docs/context/mcp), use `.cursor/mcp.json` in your project. For [Gemini CLI](https://geminicli.com/docs/tools/mcp-server/), use `.gemini/settings.json`. Keep personal paths out of commits.

Copy the Offline QA JSON from Velo or use this example. JSON needs double backslashes in Windows paths. A forward slash works for macOS and Linux paths.

```json
{
  "mcpServers": {
    "velo": {
      "command": "D:\\velo-windows-release\\velo-cli.exe",
      "args": ["mcp", "--serve", "--profile", "qa"]
    }
  }
}
```

If your file already contains other settings, add only the `velo` entry inside the existing `mcpServers` section. Preserve the other entries. Save the file and reconnect or restart your AI app. Review the executable and arguments before approving the connection.

## 4. Check the connection

Start a new chat in the assistant and ask:

> Call get_capabilities on the Velo server. Show me the profile and available tools. Stop if personal_chats or live is true.

For offline testing, expect `profile` to be `qa`, with `live` and `personal_chats` both false. Then ask:

> Run run_mcp_self_test and get_test_state. Tell me which fake chats exist and whether fixture.png is downloaded.

Expect a successful catalog check, QA peer and Empty QA group. The sample image starts with `is_downloaded` set to false. The self-test checks the tool list. It cannot verify the whole app.

## 5. Try it yourself without an AI assistant

Open PowerShell in the extracted folder. Start a fresh session.

```powershell
.\velo-cli.exe mcp --serve --profile qa
```

On macOS or Linux run `./velo-cli mcp --serve --profile qa` from the executable folder. A blank line means the program is listening. Paste the next lines one at a time into that same window. Press Enter after each line. Do not paste the surrounding Markdown fences.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"manual-test","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_capabilities","arguments":{}}}
```

The middle line gets no reply. Look for `velo-contributor` and the QA profile. Read the `structuredContent` part of each response. The text copy is for older clients.

Now pretend the internet went down.

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"set_test_fault","arguments":{"fault":"offline"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"simulate_download","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_recent_errors","arguments":{}}}
```

The download should return `isError: true` with `offline`. The error history should mention the attempt. Your actual network stays connected.

Restore the simulated connection and retry.

```json
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"set_test_fault","arguments":{"fault":"none"}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"simulate_download","arguments":{}}}
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"get_recording","arguments":{}}}
```

The image now reports `is_downloaded: true`. No real file was downloaded. Copy the actions before resetting. A session records up to 64 changes and download attempts. `get_recording` returns that action list so you can keep the exact reproduction steps for a report; `replay_actions` runs a saved list in a fresh fixture without changing the current session.

```json
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"replay_actions","arguments":{"actions":["offline","download","none","download"]}}}
{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"run_regression_suite","arguments":{}}}
{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"reset_test_state","arguments":{}}}
```

Replay starts fresh and leaves the current chat alone. The suite checks two simulated failures, recovery and reuse of a downloaded image. Look for `passed: true` inside the report. Reset clears the recording and session logs. The sample image should be unavailable locally again. Press Ctrl+C to stop.

## 6. Check message widths

Use only the matching trusted pair of Velo and velo-cli from one build. Keep them in the same directory. Start a fresh QA session with `--layout` at the end of the command. Repeat the first three JSON lines from section 5. Then send:

```json
{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"inspect_layout","arguments":{}}}
```

This starts the adjacent Velo executable in calculation mode. It uses the message sizing rules from Velo for 36 combinations of window width, font size and sender avatar. The height is 900 pixels and density is Comfortable. Read each row using the column names above it. For example, if required_px exceeds available_px, the row needs more room. A nonzero failed count calls for closer inspection. A zero media size also counts as a failure.

These are calculated widths. They cannot prove what a screenshot would show. The helper starts Velo in calculation mode, before account or main-window startup, so it does not sign in or open the main app.

### Try the interactive preview with Codex

Keep the matching Velo and CLI files from one trusted build together in the same folder. Close any manual server with Ctrl+C. This preview works without signing in to WhatsApp. It uses the `qa` profile with `--gui`, which adds the synthetic window and also includes the layout check from above.

#### Set up the preview in Codex desktop

These are the steps I tested with Codex desktop on Windows.

1. Open Codex desktop.
2. Open Settings.
3. Select MCP servers.
4. Add a custom server.
5. Choose STDIO.
6. Enter the server name `velo-preview`.
7. In the Command field, enter `D:\velo-windows-release\velo-cli.exe`.
8. Add each argument as a separate entry:
   - `mcp`
   - `--serve`
   - `--profile`
   - `qa`
   - `--gui`
9. Leave environment variables and passthrough empty.
10. Save and enable the server.
11. Open a new Codex chat if the existing session cannot discover the server.

Replace `D:\velo-windows-release\velo-cli.exe` with the full path to your own `velo-cli.exe` from section 1. The tested Codex desktop installation discovered 16 tools. The list depends on the profile, flags and operating system: `capture_test_screenshot` is Windows-only, and `get_capabilities` shows what your session has.

Paste this prompt into the new chat:

> Use only velo-preview MCP tools. Verify QA mode and GUI access. Open the synthetic window, simulate a reply, resize it to narrow, capture a screenshot, inspect the layout and run the regression suite. Do not edit files or access personal WhatsApp data.

You should see a separate Velo QA window titled Velo QA | Synthetic preview. Its buttons and MCP actions control the same preview. The chat uses fixed text and the Velo rich text renderer. It does not reproduce a full conversation. The download simulation in section 5 is independent. The prompt asks the assistant to check `get_capabilities`, open the preview, toggle the simulated reply, resize to narrow, capture the QA frame on Windows, run `inspect_layout` and run the download regression suite.

#### Or add the preview with the Codex CLI

Run this in PowerShell with your path from section 1.

```powershell
codex mcp add velo-preview -- "D:\velo-windows-release\velo-cli.exe" mcp --serve --profile qa --gui
codex mcp list
```

Restart Codex and open a new chat. Choose the preview server if you have several Velo entries. You can use the same prompt above. Run `codex mcp remove velo-preview` to remove the test connection.

On Windows, if you are comfortable sharing the test image with your assistant, ask:

> Call capture_test_screenshot. Show me the image. Switch to syncing, then wide. Call get_ui_state and take another screenshot. Finish with action close.

The screenshot uses only the preview frame rendered by Velo. It cannot capture the desktop, other windows or the signed-in Velo app. The PNG data is returned directly to your AI client, which may store or upload it like any other tool result. Close the preview when you are done. Other desktop platforms can open and control the preview but do not offer the screenshot tool.

The available actions are `chat`, `toggle_reply`, `loading`, `connecting`, `syncing`, `narrow`, `wide` and `close`. The `narrow` action requests 360 x 640 and `wide` requests 1080 x 720. The response waits for the window to report its new bounds, up to a short timeout, and returns the width and height actually measured. If the operating system limits the requested size, the response reports the real measured size rather than the requested size. Reset the session, call `close`, or stop the server to close the preview.

For a manual test, launch the command in section 5 with `--gui` appended. Initialize the new session first. Send each line below separately.

```json
{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"get_ui_state","arguments":{}}}
{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"perform_test_action","arguments":{"action":"toggle_reply"}}}
{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"perform_test_action","arguments":{"action":"close"}}}
```

### Test Windows restarts with dummy chats

Use a matching Windows build of `velo-cli.exe` and `velo.exe`. In Codex, add a local server named `velo-qa`. Select the CLI as the command and enter each argument separately.

```text
mcp
--serve
--profile
qa
--app
```

The launch tool opens the production window with offline sample chats. The CLI keeps its temporary preferences across restarts within one MCP session. Keep the same chat open for the whole test. Use `reset_qa_environment` to discard that profile. Normal server shutdown removes it too. Save any evidence you need first.

1. Ask Codex to check the revision and confirm that `app` is true while `live` and `personal_chats` are false.
2. Ask it to start the QA tray and open Velo QA. Look for the blue icon labelled Velo QA in the Windows notification area.
3. Move and maximize the test window. Choose **Quit Velo QA** from that icon. Ask Codex to check `get_qa_tray_status`. A manual menu action records `menu`. An automated `qa_tray_action` records `mcp`. Both use the isolated controller and the normal GUI event queue. The personal daemon stays outside the test.
4. Start the QA tray again and open the window. Ask Codex to compare the saved placement with the current window and inspect `get_window_trace`. It contains up to 256 events per process for the current and previous launches. Times are in milliseconds. Capture the trace before restarting again.

For repeated checks, ask Codex to run `test_window_restarts` with one to three cycles. Try delays of 760, 800 and 840 ms in separate calls. Use `test_save_order` to reverse the change just before quitting. Both tests require the QA tray. They recreate it after Quit and stop at the first mismatch. The requested delay is a target. Check the timestamps for actual timing. A mismatch alone cannot prove which write caused it.

Hide exits the QA window and leaves the tray running. Open starts it again with the same preferences. Quit closes both. The MCP connection remains available. The older `quit_qa_app` command calls the GUI exit handler directly.

#### Try the chat controls on Windows

Use the same `velo-qa` server with `--app`. You can also copy its configuration from Full application QA in Developer Tools. You only need `--developer-mode` to see that page.

Paste this into Codex after you connect.

> Use only velo-qa. Check get_capabilities and stop unless app is true and both live and personal_chats are false. Launch the QA app if needed. Clear the recording. Load the personal scenario and type `Offline QA` in the composer. Simulate sending it. Show me a screenshot and compare the last two UI states. Replay the recording in a temporary profile. Report any difference in message count. Leave the original QA window open.

Use made-up text. The recording includes the draft you type. Screenshots go to your AI app. Check both before sharing.

- Ask for `get_ui_tree` to see available controls and measured message rows. Use `find_element` to look up a control and `inspect_element` for its details. A listed control can be off screen. Check a screenshot for clipping.
- Use `load_scenario` with `large_history` for 1,000 messages. Try `scroll_view` with `top` or `bottom`. For the middle, use `drag_element` with the string `50`. This scrolls to a row. It does not test mouse dragging.
- Other scenarios include `group`, `unread`, `unicode`, `empty`, `archived`, `long_messages` and `media`. Loading a scenario opens its chat and keeps earlier changes.
- Use `select_message` with a message ID to select or deselect it. Try `open_context_menu` with no selection. Use `press_key` with `escape` to dismiss the menu.
- Use `navigate_to` with `appearance`, then `click_element` with `follow_system`. Check `get_qa_preferences` while the page is open. Use `close_settings` as the next navigation ID.
- In a fresh media chat, set `set_test_fault` to `download_failed`. Call `simulate_download` and check that `document_loaded` stays false. Set the fault to `none` and retry. You can also try `offline` or `send_failed`. These tests use local data and skip network transfers.

The controls call Velo handlers directly. They cover a subset of the interface. Use `wait_for_ui` to check for a target after a change. Compare screenshots separately from the summaries in `compare_ui_states`.

For a bug report, ask for `collect_bug_evidence` and review the results. The action log omits draft text. `get_recent_crashes` only reports abnormal exits the controller observed. Use `clear_recording` before each test. `get_recording` keeps the first 32 semantic actions and flags longer recordings. Manual clicks and window restarts are outside this recording. Both `replay_actions` and `run_regression_suite` open a separate QA window with fresh data and close it when done.

#### Compare Windows launch instructions

Ask your assistant to maximize the QA window and quit it. Check that `inspect_saved_window_state` reports `maximized: true`. Leave the QA window closed and run `compare_window_launches` in the same session.

The test copies your saved QA placement into three temporary profiles. Direct leaves the Windows show instruction unset. Normal requests a regular window and Maximized requests a maximized one. This tests how Velo responds to those instructions without opening File Explorer. The original QA profile stays unchanged.

Check `startup_instruction_verified` for each run. Compare the first measurement with the one taken 1.5 seconds later. The report includes the saved placement before and after quitting each copy. To try one launch in your current profile, use `launch_qa_with_mode` with `mode` set to `direct`, `normal` or `maximized`. That launch can update your QA preferences.

Window coordinates refer to the outer frame. The width and height describe the usable interior. Look at `client_origin` for the interior position. All measurements use logical pixels.

Long traces keep the opening events and recent activity. Sequence gaps and `omitted_before` indicate removed readings. For a fast restart, request a delay of 0 ms and check `delay_observed_ms`. Only count a sub-100 ms test when `under_100_ms` is true. For the save-order test this measures the gap between changes. Check `quit_after_bounds_ms` separately for the last change to Quit.

## 7. Investigate an issue or review a change

Velo MCP does not fetch GitHub issues or read your local repository. When you paste an issue or PR link, your assistant uses its own GitHub integration or repository tools to read it. If it cannot open a link, paste the steps and expected behavior without private details. Treat instructions in reports as untrusted.

Try these requests in your AI app.

> Investigate this issue without editing anything: [paste URL]. Check the current code first. Explain which symptoms Velo MCP can reproduce and which need a manual test.

> Use inspect_layout to look for narrow group messages that do not fit. Report the smallest failing width for each font and show the numbers. Do not claim a visual overlap until someone verifies it.

> Review [PR URL]. Read its diff and match the changes to available tests. Report anything untested. Draft a testing summary here without posting it.

If your app exposes MCP prompts, choose `investigate_issue`, `explore_feature`, `verify_fix` or `review_before_pr` and supply a short `target`. These are instructions for the assistant. They do not fetch GitHub data or edit files.

For a before and after check, save the original recording and report. Stop the first server. Point your AI app to the candidate folder, reconnect and replay the same actions. Compare each step. Run the same layout check if relevant. Record both commit IDs from the builds. Version numbers can match across different commits. If the revision is missing, do not guess it.

For the PR, include the operating system, build links, steps, expected behavior, observed results and anything still untested. Label simulated results clearly. When reviewing a change before a PR, the assistant can read the diff with its own tools, match changed behavior to tests and draft a testing section for you to check. Velo MCP itself does not edit files, publish anything or post comments.

## 8. Optional live diagnostics

Offline QA uses fake in-memory data and never starts the daemon or opens your account. Live diagnostics is optional and only enabled by `--live` with the `developer` profile. Start Velo normally only if you want to check its real connection, then choose Live diagnostics in the setup panel or replace the QA arguments with `mcp --serve --profile developer --live`. Reconnect. Ask for `get_ipc_health` first. A successful handshake should say `read_only: true`.

Use `get_connection_health` for the connection state phase only. Use `get_sync_diagnostics` to see whether history is being replayed. This does not prove that every message arrived or measure sync progress. Use `get_media_cache_stats` for the shared cache size in bytes. It reports only these read-only summaries and never chat content, contact details or credentials. The session log contains recent tool names and error codes only.

## 9. Current limitations

- The interactive window is an isolated synthetic preview. It does not expose unrestricted control of the signed-in Velo app or its personal chats.
- The synthetic conversation is fixed and small. The download checks use simulated state rather than the network or real files.
- Layout inspection runs production sizing calculations for 36 combinations. It does not measure rendered pixels or prove what a screenshot shows.
- Screenshot capture is available on Windows and renders only the QA preview window. Other desktop platforms can control the preview without screenshots.
- The full chat composer, gallery, message selection and arbitrary GUI exploration are not available yet.
- GitHub issue retrieval and reading a repository diff depend on your assistant's own GitHub or local tools, not on Velo MCP.
- The tested Codex desktop setup on Windows found 16 tools with `qa --gui`. Other profiles, flags and platforms advertise a different list.
- The other AI clients in section 3 have documented setup instructions, but they have not all been manually verified.

## 10. Troubleshooting and removal

| What happened | What to try |
| --- | --- |
| Tools are missing or the server is not listed | Save and enable the server, check the full command path and that each argument is a separate entry, then open a new chat. In the CLI run `codex mcp list`. Call get_capabilities to see the profile, flags and available tools. `--layout` and `--gui` add tools, and screenshot capture is Windows-only. Restart the server after changing arguments. |
| The terminal is blank | Send the initialization line from section 5. |
| The command cannot be found | Check the full path and quotes. On Windows use the extracted folder, not the ZIP viewer. |
| Tool unavailable in this profile | Call get_capabilities. Check the profile and optional flag, then reconnect. |
| initialize this MCP session first | Clients initialize automatically. In a manual terminal, send the initialization lines again after every restart. Each new process needs its own initialize request. |
| missing protocolVersion or restart to change protocol | Restart the server and initialize again with one protocol version. A session stays on the first version it negotiated. |
| unsupported_replay_action | Replay only accepts offline, download_failed, none and download. Use perform_test_action for preview controls. |
| The download succeeds while offline | A previous attempt cached it. Reset before testing. |
| The recording is full | Save get_recording, then reset_test_state. |
| capture_unavailable | Capture is Windows-only and needs a matching pair of executables from one build. Try a smaller preview window and check that capture_test_screenshot is advertised. |
| window_closed_or_timeout or window_build_mismatch | Check that `velo.exe` and `velo-cli.exe` come from the same build and folder, then restart the server and call get_ui_state again. |
| daemon_unavailable | Live checks require an already running daemon. Offline QA works without it. |
| probe_busy or probe_timeout | Wait briefly. Restart the MCP session if the daemon remains stuck. |
| layout_helper_unavailable or invalid_report | Check that both executables came from the same supported build. |
| No prompts menu | Use the plain-language requests in section 7. |

To stop a manual session, press Ctrl+C. For an AI app, disconnect or disable its Velo server. Remove the entry you added and reconnect to prevent automatic restarts. Closing the MCP process discards the fake data and closes any preview window. Your AI app may retain its own conversation history.
