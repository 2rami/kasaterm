# Lua settings (init.lua) and scripts

Read this only when you edit KasaTerm's `init.lua` for the user or run a `kasaterm-cli do` script. The API and examples are in
`docs/lua.md` of the KasaTerm repository (read that file to see them without connecting to the app).

## Editing init.lua

- It is `init.lua` in the settings folder (`~/.config/kasaterm/init.lua` on Mac and Linux, `%USERPROFILE%\.config\kasaterm\init.lua` on Windows). It is the user's file.
  Read what is there before you edit, and change only the lines you were asked to. Do not rewrite it or "tidy up" other lines. The same goes for `require` files in that folder.
- You may create the file if it does not exist. Do not create it somewhere else (in a repository or a temporary folder) and link to it; `require` reads only inside the settings folder.
- After editing, run `kasaterm-cli config reload` and check that there are 0 errors. If it exits with 1, fix the `init.lua:line` in the output and run it again. Do not leave it broken
  (the previous settings stay in effect, and the user thinks the edit did nothing).
- When you bind a shortcut, check whether it covers a key the user already uses (default keys are in the named actions table of `docs/lua.md`). Letters and movement keys can only be bound with a modifier.
- `kasa.set` makes init.lua own a value from the settings screen (changing it on screen reverts at the next reload). When the user says "change the default",
  use the settings screen or that value's original place instead of `kasa.set`.
- When you finish, tell the user what you changed (the lines and their effect) and the result of `config reload`. Edit another machine's init.lua in a pane of that machine; there is no way to change this
  machine's settings remotely.

## Scripts

- Run a one-time action with `kasaterm-cli do -e '…'` or a file. The value you `return` is printed as JSON.
- A script that uses `kasa.on` or a timer keeps running. Follow the long job rules (`guide jobs`) and set its end with `--for`.
- A script runs inside the app with the user's permissions. Use scripts that change the pane or room the user is looking at (`kasa.pane.focus`, `kasa.room.switch`, `kasa.pane.close`)
  only within the scope you were given.
