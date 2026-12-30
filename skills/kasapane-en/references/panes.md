# Working with panes and rooms

Read this only when you actually look up or change KasaTerm panes, tabs or rooms.

- Use `kasaterm-cli`. It connects through the current `KASATERM_SOCKET_PATH`. If you cannot confirm the connection, do not substitute another socket or port.
- `where` shows position, `board --all` shows characters and identities, and `activity` shows what the tools really returned. Look up only what you need.
- `%N` can be reused. Use the target you just looked up, and pin the full `address` from the board for remote work and automation. Name another machine's pane as `%N@machine` or by a unique name.
- `split right` divides the calling pane. Save the returned ID and use it afterwards. Move focus only when you need to, and say so explicitly.
- `tell --raw` is for putting a command into an empty shell you own. It only types the text, so add `--enter` to run it. Use plain `tell` for a running Claude or Codex and for a person's input box.
- Before `close`, check the target and its uncommitted changes. Do not get around the protection with broad patterns or `--force`. Closing a remote pane also affects the original, so first confirm it is the one the user means. Clean up a finished pane you summoned with `close --address '<address JSON>' --room-if-last`. The source checks the success report and idle state again, the GUI verifies the exact identity, and if it was the last pane the room closes too. The user's last room is protected.
- A pane's name is the real session name of its harness. `rename-window %N 'name'` types `/rename name` into a Claude or Codex pane, even while it works. Your own pane is `$KASATERM_PANE_ID`. Rename it as soon as the task changes so the minimap shows the current task.
- `bind-transcript`, `turn` and `attention` are for the app itself. Do not call them for ordinary pane work.

## Laying out a workroom

- If one task opens three sessions or fewer, do not make a new room. Stay in the current one with a local `summon` (next to your pane) or `summon --tab`. Open a new workroom only to run four or more side by side.
- Make a room for a purpose, not for a machine or a repository. First look for the same workroom with `where`, and give a room a short task name the user can recognize. Do not rearrange the user's existing layout each time.
- Put characters on the same task in that room with `summon --beside '<full address JSON of an existing pane>' --cwd /work/path --name 'task' 'brief'`. If the calling character's room is the right one, a local `summon` puts the new one next to its pane. On another machine, always give the position, not just `--machine`.
- When you need a new workroom (four or more, or the other machine has no such room), call the first character with `summon [--machine machine] --new-room 'task name' --cwd /work/path --name 'task' 'brief'`. Do not leave an empty shell behind. From the next character on, use the returned address with `--beside`. For remote and new-room summons, wait for completion with the returned `wait` command.
- If an older version has no `--new-room`, use `window-new --on machine`, then `rename-window --room` on the returned empty pane, then summon next to that address. Close only the empty shell you made, after the character is up. To move an existing character without starting it again, use `move <address> <target pane address on the same machine> direction`.
- Split by default, but not so far that text becomes hard to read. Keep helper jobs in tabs or run them one after another, and give a separate named room only to four or more independent subtasks. After laying things out, check room, tab and size with `where`. A mirror's layout affects the original, so arrange it from the original workroom.

Common lookups: `where --json`, `peek <target> N`, `activity <target> N`, `capture --window /absolute/path.png`.
To wait for a command to finish or for text to appear, use `wait <target>` or `launch <target> --wait` instead of repeating `peek` (`guide jobs`).
For options to create, name, arrange or close, read only that command's `kasaterm-cli <command> --help`.

## Running commands on another machine

Use KasaShell instead of ssh for work on another machine. It takes one line, opens no pane, goes over the direct route, and leaves a record on that machine of who ran what.

- `sh <machine> -- <command>`. It passes standard input through and returns output, errors and the exit code as they are. 255 means the route did not open or was cut.
- Wrap it as one argument when pipes, `&&` or `~` should be handled there: `sh mini 'cd ~/repo && git pull | tail'`. Separate words are passed as they are and not expanded again: `sh mini -- git commit -m "two words"`.
- Set the folder with `--cwd`; the default is that machine's home. Stopping it here (Ctrl-C) stops the command there. Start work that should outlive the call with `nohup … &` on that machine.
- Programs that ask back (passwords, editors) need a pane: make a room of that machine with `window-new --on machine --cwd /tmp`, run with `launch --address` on the returned address, then close it with `close --address`. `window-new` without `--on` opens a mirror room here and takes over what the user was looking at.
- Send files and folders with `cp <file or folder>… <machine>:[path]` and fetch them with `cp <machine>:<path>… <destination>`, like scp. `~/` and relative paths start at that machine's home. An existing folder is merged only with `--merge`.
- Read the record with `sh --log [machine] [N]`. Words that look like secrets are masked, but pass secrets through standard input, not on the command line.
- When the app is down or the machine cannot be reached, `sh` runs the command over the ssh address in the machine list by itself (Mac and Linux; it says so on standard error). If the route opens but the command hangs, go in with `sh <machine> --ssh -- <command>` to see whether the app is at fault. While a folder permission dialog is open on a Mac's screen, commands over ssh also stop at that folder (`~/Desktop`, for example), so ask the person to answer the dialog. A command cut off midway is not run again, so check whether it finished.
- If it says the app there is too old for KasaShell, that machine needs an update. Type ssh yourself only for servers without KasaTerm. For a machine without KasaTerm, `machines connect ssh://user@host[:port] --name name` places a server there and adds it to the list. Tell the user first what gets installed (one server in `~/.local/bin` and a user process) and get permission. Do not install it on company servers or other people's machines.

## Showing panes in a phone browser

When the user asks for a link or QR to watch from a phone, run `share` and put the link and the returned QR block in your answer as they are. The phone needs no app and no login.

- Without more detail, share only this pane. Use `--room` for this room and `--all` for the whole computer. Set the time with `--for 30m` or `--for 2h` (one hour by default).
- With `--room` or `--all`, also say that the link opens only after the user compares the number on the phone with the notice at the top of the computer screen and allows it. The user does that, and turning on replies, on screen. Do not press it for them.
- For a link meant for someone else, share only this pane, and say that the first phone to open it sees the whole screen of that pane.
- Close it with `share close <id>` when it is no longer needed. `share list` shows what is open.

## App screen and restart

- `app inspect [--machine machine]` reads the current room, pane, OS focus, waiting or running restore, and what a restart would affect. Do not assume that the selection in a background app is what the user is looking at.
- See the real monitor once with `app screen [--machine machine] [--display number] --out /new/path.jpg`. The OS manages screen recording permission, and the request is refused with 409 if that machine's app does not have it.
- Restore with `app restore … --expect <revision from the last inspect>`, and restart with automatic restore with `app restart … --expect <revision>`. Do it when the user has allowed it, and do not ask again for approval you already have. Add `--interrupt` if you may interrupt running work. This option does not get past unsaved documents.
- Check the job_id of the restart with `app-restart status`, and check in the new app's `app inspect` that the restore is complete. Restoring a conversation is not the same as resuming interrupted work. `app update-check … --expect <revision>` only opens the standard update window. The details are in `docs/app-controls.md` of the KasaTerm repository.
- For ssh, editors, `tail -f`, development servers and programs announced through OSC 7577 in shell panes, only the rules the person turned on in Settings start again after a restart (off by default). `resume` in the `app restore` items shows what will start again. `kasaterm-cli resume-exec <id>` in a pane is a line the app typed, so leave it alone. The details are in `docs/program-resume.md`.
