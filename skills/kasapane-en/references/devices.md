# Adding a device

Read this only when the user wants to add a phone or another computer to KasaTerm. A person can do it in Settings → Connected devices → "Add device".

First see with `kasaterm-cli machines` whether the device is already there, and find out whether it is a phone or a computer.

## Phone or tablet: signing in is enough

Scan "Show QR…" under "iPhone·iPad" to get the app, and sign in with the same KASA account as this computer. Computers that are on appear by themselves.
Settings → Accounts shows whether this computer is signed in. To connect without signing in, scan the connection QR on the next page.

## Computer: enter the address once

**Signing in to the same account does not connect two computers.** This computer must be able to reach the other one over SSH.
Add it on one side and it also appears in the other side's list.

1. On the other computer, download KasaTerm from kasa.page, install it and open it.
2. Let that computer accept SSH. On a Mac it is System Settings → General → Sharing → Remote Login; on Windows it is the OpenSSH server. A person turns it on at that computer.
3. Register this computer's public key there. On Mac and Linux it is `ssh-copy-id user@address`, and the person types the password. The app connects in the background and cannot ask for a password.
4. Check that `ssh -o BatchMode=yes user@address true` ends quietly. If it does not, the app will not connect either.
5. In Settings → Connected devices → "Enter address…", enter a name and `user@address` (or an alias from `~/.ssh/config`) and save. You are done when `kasaterm-cli machines` shows it as connected (「붙음」).

The address must be reachable, for example on the same router or over a VPN. After the first connection the app switches to a faster direct path by itself.

For a Mac or Linux machine where you will not install KasaTerm (a server, for example), use `kasaterm-cli machines connect ssh://user@address[:port] --name name`. It puts one small server in that computer's
`~/.local/bin` and runs it as a user process. Say what gets installed and get permission first. Windows does not have this path.

## Rules

- Do not take a password or verification code and type it for the user. Turning on remote login, registering a public key and installing the server all open a door to that computer, so confirm with the user first.
- Do not add company servers or other people's computers.
- Change the name, color and icon with "Edit" on that device in Settings → Connected devices. `kasaterm-cli machines --history` shows why a device does not connect.
