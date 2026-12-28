<p align="center">
  <img src="docs/readme/icon.webp" width="112" alt="">
</p>

<h1 align="center">KasaTerm</h1>

<p align="center">A GPU terminal for running AI coding agents side by side.</p>

<p align="center">
  <a href="https://github.com/2rami/kasaterm/releases/latest"><img src="https://img.shields.io/github/v/release/2rami/kasaterm?style=flat-square&label=release&color=19B7F2&labelColor=141414" alt="latest release"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20iOS-DCF26A?style=flat-square&labelColor=141414" alt="macOS · Windows · iOS">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/2rami/kasaterm?style=flat-square&color=FBFAF6&labelColor=141414" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://kasa.page">Website</a> ·
  <a href="https://kasa.page/#launcher">Download</a> ·
  <a href="docs/">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

<p align="center">
  <img src="docs/readme/tsuyu.webp" width="72" alt="Tsuyu">
  <img src="docs/readme/ame.webp" width="72" alt="Ame">
  <img src="docs/readme/shizuku.webp" width="72" alt="Shizuku">
  <img src="docs/readme/kiri.webp" width="72" alt="Kiri">
  <img src="docs/readme/nagi.webp" width="72" alt="Nagi">
</p>

KasaTerm runs Claude Code, Codex and plain shells in split panes and shows what every agent is doing in one window. Each agent gets a character, so you can tell at a glance who is working, who is waiting and who needs you. Sessions can move to another machine, and the iOS app lets you check in and approve commands from your phone.

## Install

The easiest way is [KasaLauncher](https://kasa.page/#launcher). It installs KasaTerm, keeps it updated, and lets you pick the stable or preview channel. Every release ships to both channels. The app itself checks every hour, downloads new versions in the background, and on macOS relaunches into them when none of its windows are visible and nothing would be interrupted (running agents, commands, unsaved documents). Settings → General shows the update status at the top; turn off "Download updates automatically" there to be asked first.

To install by hand, download the latest release from [Releases](https://github.com/2rami/kasaterm/releases/latest):

| Platform | File |
|---|---|
| macOS (Apple Silicon) | `.dmg`, then drag KasaTerm to Applications |
| Windows (x64) | `.msi` |
| iPhone and iPad | KasaTerm Mobile, installed through [Ad Hoc](docs/ios-adhoc-install.md) |

Sign in with the same KASA Account on your computer and phone to connect them.

## Agents in panes

Split the window with the toolbar buttons or by dragging a pane. There is no prefix key to learn. Start Claude Code or Codex in any pane and its chat and task tree show up live next to the terminal.

The sidebar map draws every pane in the window: which character sits where, what is running, and which pane is waiting for you. Panes you are not watching can be put away without killing them.

Agents can talk to each other across panes and rooms. `kasaterm-cli board` shows what everyone is doing and `kasaterm-cli tell` sends a message to a pane. A message to a closed pane is stopped before it is sent.

## Characters

Every agent pane gets a KASA character with a name, a color and a pixel portrait. The default roster is Tsuyu, Ame and 28 more, all original. New panes take the first free character. Theme packs can replace the roster, the art and the color presets, and you can narrow the roster in Settings.

## Accounts and limits

Claude and Codex account slots live in the status bar. Switch accounts and running Claude panes on every device talk on the new one from their next request; panes stopped at a usage limit pick up where they stopped. The bottom bar shows the 5 hour and 7 day limits and what is using them up.

MCP servers, plugins, agents, commands and hooks are listed by harness and scope on one screen, and you can turn each one on or off there.

## Across machines

A pane is not tied to one computer. Move a running Claude or Codex session to another machine and its conversation, model, working directory, uncommitted changes and unpushed commits go with it. The original window keeps a mirror of the pane.

```bash
kasaterm-cli machines              # list machines you can move to
kasaterm-cli machines move %3 mini # move pane %3 to the machine named "mini"
```

A phone joins as soon as it signs in to the same KASA account. For a computer, enter its SSH address once under Settings, Connected devices, Add device. Sessions running there then appear in your list. See [moving sessions](docs/session-transfer.md) for targets, scheduling and failure checks.

## On your phone

When the app starts it gets its own address from the relay. Open it on your phone, pick a room and a character, and the pane opens as it is. The connection comes back on its own when the screen turns on. KasaTerm Mobile adds push notifications and lets you approve commands from the phone.

## Scripting

`kasaterm-cli` ships with the app and controls panes, rooms and characters from any shell. `kasaterm-cli guide` prints short how-to topics and works without the app running.

Configuration and scripts can be written in Lua: `init.lua` runs at startup and `kasaterm-cli do script.lua` runs a script inside the app. See [docs/lua.md](docs/lua.md).

A Claude Code plugin teaches agents the same commands:

```bash
claude plugin marketplace add 2rami/kasaterm
claude plugin install kasapane@kasaterm
```

<details>
<summary><b>Keyboard shortcuts</b></summary>

macOS uses `Cmd`. Windows and Linux use `Ctrl+Shift`, so plain `Ctrl+letter` still reaches the shell.

| Action | macOS | Windows / Linux |
|---|---|---|
| Split, stacked | `Cmd D` | `Ctrl Shift D` |
| Split, side by side | `Cmd Shift D` or `Cmd E` | `Ctrl Shift E` |
| Close pane | `Cmd W` | `Ctrl Shift W` |
| Next / previous pane | `Cmd ]` / `Cmd [` | `Ctrl Shift ]` / `[` |
| Focus pane in a direction | `Cmd Option Arrow` | `Ctrl Shift Alt Arrow` |
| Swap with pane in a direction | `Cmd Option Shift Arrow` | |
| Zoom whole UI | `Cmd =` / `Cmd -` / `Cmd 0` | `Ctrl =` / `Ctrl -` / `Ctrl 0` |
| Zoom focused pane font | `Cmd Shift =` / `-` / `0` | `Ctrl Alt =` / `-` / `0` |
| New window | `Cmd T` | |
| Switch to window 1 to 9 | `Cmd 1` to `Cmd 9` | |
| Accept suggestion | `Right` / `End` / `Ctrl E` | |
| Accept one word | `Option F` | `Alt F` |
| Delete one word | `Option Backspace` | `Alt Backspace` |

Resize panes by dragging the divider. Drag a pane onto another to merge or split.

</details>

## Terminal engine

The engine is split into crates you can use without the app.

| Crate | What it does |
|---|---|
| [`kasa-cells`](crates/kasa-cells) | wgpu cell renderer. Glyphs are baked once into a swash atlas and drawn as one instance per cell. Box drawing, CJK and emoji fallback, Display P3 output on macOS. Framework neutral, so it pairs with `alacritty_terminal` or `wezterm-term`. |
| [`kasa-pty`](crates/kasa-pty) | PTY host on `portable-pty` and `alacritty_terminal`. The same code path runs on ConPTY and Unix PTYs. |
| [`kasa-ime`](crates/kasa-ime) | Hangul input automaton that does not depend on the OS IME. |
| [`kasa-socket`](crates/kasa-socket) | cmux compatible JSON-RPC server over a Unix socket, plus `kasaterm-cli`. |
| [`kasa-bridge`](crates/kasa-bridge) | tmux control mode (`-C`) bridge with no GUI dependency. |

The full crate list and dependency graph are in [docs/workspace.md](docs/workspace.md).

## Build from source

```bash
git clone https://github.com/2rami/kasaterm.git
cd kasaterm
cargo run -p kasaterm            # debug build
cargo run --release -p kasaterm  # release build
```

`scripts/build-app.sh` builds the macOS `.app`. `scripts/windows/package.ps1` builds the Windows `.msi` and portable ZIP, then unpacks the MSI to check that nothing is missing.

## License

[MIT](LICENSE). If KasaTerm is useful to you, you can [sponsor the work](https://github.com/sponsors/2rami).

<p align="center"><sub>
  <a href="https://kasa.page">kasa.page</a> ·
  <a href="https://kasa.page/terms/">Terms</a> ·
  <a href="https://kasa.page/privacy/">Privacy</a> ·
  <a href="mailto:support@kasa.page">support@kasa.page</a>
</sub></p>
