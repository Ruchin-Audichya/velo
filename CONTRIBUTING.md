# Contributing to Velo

Thanks for wanting to help. Velo is a native WhatsApp client for Windows, Linux and Apple Silicon Macs, written in Rust and drawn on the GPU with GPUI. It exists to be fast and light, and contributions of every size are welcome: a typo fix, a bug report, a translation or a whole feature.

## Ways to help

- **Report a bug.** [Open an issue](https://github.com/Ruchin-Audichya/velo/issues/new/choose) with a synthetic example, your operating system, package and reproduction steps.
- **Bring Velo to your language.** It is one file of plain sentences, and you can check it without building Velo. [Here is how](docs/localization.md#add-your-language).
- **Suggest a feature.** Use the feature request form. Say what problem it solves for you, not only what it should look like.
- **Pick up an issue.** Anything labelled [`good first issue`](https://github.com/Ruchin-Audichya/velo/labels/good%20first%20issue) is a gentle way in. Comment on it first and wait to be assigned, so two people don't do the same work. If you can't finish, say so, and somebody else can take it.
- **Ask or share ideas** in [Discussions](https://github.com/Ruchin-Audichya/velo/discussions) or on the [Velo Discord](https://discord.gg/BaYD2g4WCP).

For anything big (a new screen, a protocol change, a new dependency), open an issue to talk it through before writing code. That saves you from building something that can't be merged.

## Winter of Code Social (WOCS)

Velo has been accepted for [Winter of Code Social 2026](https://woc.codesocial.tech/). Registered participants are welcome to help with real, useful improvements.

- Start with [WOCS issues](https://github.com/Ruchin-Audichya/velo/labels/wocs), and comment with the task you want to work on before starting. Agree on a small scope with a maintainer or mentor; existing claims take priority.
- AI-assisted contributions are welcome. Understand and be able to explain every change, review generated code yourself, test it, and disclose meaningful AI assistance in your PR. Never share private messages, session data, credentials, or personal information with AI tools or in PRs. No speculative or mass-generated PRs.
- For eligible PRs from registered WOCS participants, a maintainer or mentor assigns the exact label `wocs` plus one of `level 1` (small, 2 points), `level 2` (moderate, 5 points), or `level 3` (complex, 11 points). Check both labels before merging. Issue labels are guidance; the actual PR level is based on the contribution.
- The contribution guide and normal review, test, and privacy requirements still apply. Leaderboard credit depends on the program's tracking system; acceptance alone does not guarantee credit.

## Social Winter of Code (SWoC)

Velo also takes part in [Social Winter of Code](https://www.swoc.in/), from 1 January to 30 March 2027. The same rules hold, for AI tools too. Say in your pull request that you are in SWoC, and a maintainer adds `SWoC27` plus one of `Easy`, `Medium` or `Hard`, by how hard the change is.

## Set up

Read [the build guide](docs/building.md) for platform requirements and the separate web toolchain. For native development you need

- **Rust.** The version is pinned in `rust-toolchain.toml`, so `rustup` installs the right one on its own.
- **On Windows, the MSVC build tools** (Visual Studio Build Tools with "Desktop development with C++").
- `git`.

```bash
git clone https://github.com/Ruchin-Audichya/velo
cd velo
cargo build --locked
./target/debug/velo
```

That builds the window (`velo`), the background service that holds the WhatsApp session (`velod`) and the command-line client (`velo-cli`). The window starts `velod` beside it automatically. Link it like WhatsApp Web: *Settings → Linked devices → Link a device* on your phone.

A tip if you already use Velo day to day: a development build shares the same sign-in and data folder (`%LOCALAPPDATA%\velo`) as your installed copy, so close the installed Velo first.

## Before you open a pull request

To see **Settings > Developer Tools**, quit Velo completely and launch
`velo --developer-mode` (Windows PowerShell: `.\velo.exe --developer-mode`).
Normal launches hide this page. The CLI works independently.

On Windows, try the [chat controls walkthrough](docs/developer-mcp.md#try-the-chat-controls-on-windows). Review recordings for private text before sharing them.

The [developer MCP guide](docs/developer-mcp.md) walks through offline QA and optional live diagnostics. For a reproducible report, include the build revision and the action list from `get_recording`. Label simulated results separately from manual tests.

Run what CI runs (the exact flags live in `.github/workflows/ci.yml`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

Then:

1. **Work on a branch** of your fork, named for the change (`fix-badge-clipping`, `feature-message-search`).
2. **Keep it focused.** One fix or feature per pull request is far easier to review than five.
3. **Explain why**, not just what, in the description. For anything visible, add a before/after screenshot.
4. **Add a test** when you fix a bug, so it stays fixed.

## How the code is laid out

Start with [docs/engineering-rules.md](docs/engineering-rules.md). It is short and lists the decisions that aren't obvious from the code. Then read [docs/architecture.md](docs/architecture.md) and [docs/gotchas.md](docs/gotchas.md) for the area you're touching. The rules people trip over most:

- **One WhatsApp session, in the daemon.** The window (`crates/gui`) never talks to WhatsApp directly. It asks the daemon over the IPC protocol in `crates/ipc`.
- **Colours come from the theme** (`cx.theme()`), and **sizes come from the rem-based `Metrics`**, never hard-coded pixels.
- **A platform difference is a module** (`mod imp` for Windows and web), not `#[cfg]` sprinkled through the code.
- **No real personal data in tests:** no real phone numbers, names or captured messages.
- **Measure performance changes.** Compare the same build profile and workload. Separate the daemon from the window and include regressions. See [benchmarks](docs/benchmarks.md).

## Working together

Review the change, explain the concrete impact and give the author a reproducible way to check a proposed fix. Credit the original author when building on their work. Respect draft and pause requests. Keep private conversations, contact details and session files out of issues, fixtures and screenshots.

## Security

Please don't report a security problem in a public issue. Follow [the private reporting guidance](SECURITY.md).

## Licence

By contributing you agree that your work is released under the MIT License, the same as the rest of Velo (see [LICENSE](LICENSE)).

Velo is unofficial and not affiliated with WhatsApp or Meta. Please don't add anything meant to get around WhatsApp's own limits or protections.
