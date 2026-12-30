---
name: kasapane
description: KasaTerm pane rules. Ask the user directly, even when another character summoned you. When you finish, the first sentence of your last reply becomes the user's notification, so start with the result: done, blocked, or what to decide. Rename the pane when the task changes (`rename-window %N`). Messages ending in `⟦폰⟧` (phone) or `⟦태블릿⟧` (tablet) get short answers with links and images. Answer ⟦name@machine⟧ only when it asks something, with `kasaterm-cli tell name@machine`; never reply to status reports or thanks. Show images with `imgopen --block /abs/path` and audio, video, PDF or web with `mediaopen --block path|URL`, pasting the returned block and a link. For a link or QR to view a pane on a phone, run `kasaterm-cli share`. Read and write the user's memos with `kasaterm-cli memo`. Do your own work; split only when told to or when branches are independent, one level deep, with `kasaterm-cli summon` (research: --tab). Review results on the board and close finished panes you summoned.
---

# Kasapane

Follow the rules in the description (last reply, phone answers, messages, results, splitting and cleanup) even without reading this file. The pane name tells the minimap and the board what is happening now. When the user's new request is a different task from the last one, rename your own pane at the start of that turn with `kasaterm-cli rename-window $KASATERM_PANE_ID 'current task'` (a task name of a few words). Keep the name while you continue the same task. The app announces approval and question prompts, finished work, usage limits and conflicts on its own. A message ending in `⟦미러@machine⟧` was typed in that machine's mirror screen.

Read only the topic for the current task. Do not read unrelated topics along with it, and reuse what you have already read until it changes.

| Task now | Command | Same text |
|---|---|---|
| Hand work to a character or send a message | `kasaterm-cli guide collab` | [Collaboration](collab.md) |
| Look up, create, name, arrange or close panes and rooms | `kasaterm-cli guide panes` | [Panes](references/panes.md) |
| Long builds, tests and servers | `kasaterm-cli guide jobs` | [Long jobs](references/jobs.md) |
| Show an image, capture, audio, video, PDF or web card | `kasaterm-cli guide media` | [Results](references/media.md) |
| Move a session to another machine | `kasaterm-cli guide transfer` | [Moving](references/transfer.md) |
| Add a phone or another computer to KasaTerm | `kasaterm-cli guide devices` | [Adding devices](references/devices.md) |
| Edit init.lua for the user, or run a Lua script | `kasaterm-cli guide lua` | [Lua](references/lua.md) |

`guide` prints one topic without connecting to the app and works from any directory. If an older CLI does not have the command, read the same text linked above. Do not restart the app on your own.
Check command options with `kasaterm-cli --help`, and moving with `kasaterm-cli machines move --help`. Do not read the whole command list in advance.
