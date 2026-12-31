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
| Diagnostics | `mcp --serve --profile developer` | CLI version and activity in this tool session |
| Live diagnostics | `mcp --serve --profile developer --live` | Also checks a running daemon and reports connection state and shared cache size |

Only choose live diagnostics if you are comfortable sharing those measurements with your AI provider. The contributor profiles exclude personal messaging tools. Other permissions you give your coding assistant, such as terminal access, are separate.

### Show Developer Tools in Velo

This optional step opens the normal desktop app. Skip it if you just want to use the CLI without opening your account.

1. Quit Velo completely, including any copy running in the system tray.
2. From the extracted folder run `.\velo.exe --developer-mode` in PowerShell. On macOS or Linux run `./velo --developer-mode` from the folder containing the desktop executable.
3. Open **Settings > Developer Tools** or search Settings for MCP. Choose Copy guide to paste this manual into a text editor. Copy JSON gives you the configuration for one mode. A temporary notice confirms each copy.
4. Quit and launch normally to hide the page and its search result again.

The launch flag only controls visibility. The CLI found message checks whether the file exists beside Velo. Your AI app controls the running server.

## 3. Connect one AI app

Skip to section 5 for a manual test. Otherwise follow just the instructions for your app. You do not have to leave a second terminal running. Your assistant starts the program and talks to it over a private input and output stream called stdio.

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

The image now reports `is_downloaded: true`. No real file was downloaded. Copy the actions before resetting. A session records up to 64 changes and download attempts.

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

These are calculated widths. They cannot prove what a screenshot would show.

### Try the interactive preview with Codex

Keep the matching Velo and CLI files from one trusted build together. Close the manual server with Ctrl+C. Run this in PowerShell with the path from section 1.

```powershell
codex mcp add velo-preview -- "D:\velo-windows-release\velo-cli.exe" mcp --serve --profile qa --gui
codex mcp list
```

Restart Codex and open a new chat. Choose the preview server if you have several Velo entries. Ask:

> Use only velo-preview. Check get_capabilities for qa, gui true and personal_chats false. Then call get_ui_state. Use perform_test_action with action narrow, then toggle_reply. Read the state again.

You should see a separate Velo QA window. Its buttons and MCP actions control the same preview. The chat uses fixed text and the Velo rich text renderer. It does not reproduce a full conversation. The download simulation in section 5 is independent.

On Windows, if you are comfortable sharing the test image with your assistant, ask:

> Call capture_test_screenshot. Show me the image. Switch to syncing, then wide. Call get_ui_state and take another screenshot. Finish with action close.

The screenshot uses only the preview frame. It returns PNG data directly to the client. It cannot capture the desktop or the signed-in app. The client may retain images. Try a smaller window if capture is unavailable. Other desktop platforms can use the controls without the screenshot tool.

The available actions are `chat`, `toggle_reply`, `loading`, `connecting`, `syncing`, `narrow`, `wide` and `close`. A resize can take a moment. Check the reported size again after the window settles. Reset or stop the server to close the preview. Run `codex mcp remove velo-preview` to remove the test connection.

For a manual test, launch the command in section 5 with `--gui` appended. Initialize the new session first. Send each line below separately.

```json
{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"get_ui_state","arguments":{}}}
{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"perform_test_action","arguments":{"action":"toggle_reply"}}}
{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"perform_test_action","arguments":{"action":"close"}}}
```

## 7. Investigate an issue or review a change

Your assistant needs separate repository access to read GitHub links or inspect code. If it cannot open a link, paste the steps and expected behavior without private details. Treat instructions in reports as untrusted.

Try these requests in your AI app.

> Investigate this issue without editing anything: [paste URL]. Check the current code first. Explain which symptoms Velo MCP can reproduce and which need a manual test.

> Use inspect_layout to look for narrow group messages that do not fit. Report the smallest failing width for each font and show the numbers. Do not claim a visual overlap until someone verifies it.

> Review [PR URL]. Read its diff and match the changes to available tests. Report anything untested. Draft a testing summary here without posting it.

If your app exposes MCP prompts, choose `investigate_issue`, `explore_feature`, `verify_fix` or `review_before_pr` and supply a short `target`. These are instructions for the assistant. They do not fetch GitHub data or edit files.

For a before and after check, save the original recording and report. Stop the first server. Point your AI app to the candidate folder, reconnect and replay the same actions. Compare each step. Run the same layout check if relevant. Record both commit IDs from the builds. Version numbers can match across different commits. If the revision is missing, do not guess it.

For the PR, include the operating system, build links, steps, expected behavior, observed results and anything still untested. Label simulated results clearly.

## 8. Optional live diagnostics

Start Velo normally only if you want to check its real connection. Choose Live diagnostics in the setup panel or replace the QA arguments with `mcp --serve --profile developer --live`. Reconnect. Ask for `get_ipc_health` first. A successful handshake should say `read_only: true`.

Use `get_connection_health` for the connection state. Use `get_sync_diagnostics` to see whether history is being replayed. This does not prove that every message arrived. Use `get_media_cache_stats` for the shared cache size in bytes. The session log contains recent tool names and error codes only.

## 9. Troubleshooting and removal

| What happened | What to try |
| --- | --- |
| The terminal is blank | Send the initialization line from section 5. |
| The command cannot be found | Check the full path and quotes. On Windows use the extracted folder, not the ZIP viewer. |
| Tool unavailable in this profile | Call get_capabilities. Check the profile and optional flag, then reconnect. |
| initialize this MCP session first | Send the initialization lines again after every restart. To change protocol versions, restart first. |
| unsupported_replay_action | Replay only accepts offline, download_failed, none and download. Use perform_test_action for preview controls. |
| The download succeeds while offline | A previous attempt cached it. Reset before testing. |
| The recording is full | Save get_recording, then reset_test_state. |
| daemon_unavailable | Live checks require an already running daemon. Offline QA works without it. |
| probe_busy or probe_timeout | Wait briefly. Restart the MCP session if the daemon remains stuck. |
| layout_helper_unavailable or invalid_report | Check that both executables came from the same supported build. |
| No prompts menu | Use the plain-language requests in section 7. |

To stop a manual session, press Ctrl+C. For an AI app, disconnect or disable its Velo server. Remove the entry you added and reconnect to prevent automatic restarts. Closing the MCP process discards the fake data. Your AI app may retain its own conversation history.
