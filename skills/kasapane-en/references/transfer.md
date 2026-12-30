# Moving a session

Read this only when you move Claude or Codex to another machine.

- Check machines and panes with `kasaterm-cli machines` and `where`. Do not guess a machine name, SSH address or port.
- Send it with `kasaterm-cli machines move <current pane> <machine>`. Leave out the number for your own pane. To bring one here from another machine, target its mirror pane here and give `local` as the destination. For exact options see `kasaterm-cli machines move --help`.
- By default it moves after the turn ends. If you asked for your own move, end your turn after the reservation is confirmed. Waiting for the arrival inside your own turn keeps the move from starting.
- A move carries the conversation. Uncommitted files, unpushed commits, `/tmp`, data outside the cwd and long-running processes do not come along on their own. Sort out the files you need and the point to resume from first, and do not overwrite other people's changes at the destination.
- An accepted reservation is not completion. Check on the board or the screen that the same conversation and model and a real input box are ready on the destination. Only then tell the user it is fine to close the departing laptop.
- Do not assume the next work starts by itself. If the request includes resuming, send the remaining work to the latest address after you confirm the arrival.
- Failure or timeout means the state is unconfirmed. Do not close the original, force it to quit or retry with `--force` before checking. `--force` allows interrupting a turn and overwriting conflicts at the destination, so it is not part of the normal procedure.

A person can also drag a character's pane or tab onto a room of another machine or onto that machine's header.
