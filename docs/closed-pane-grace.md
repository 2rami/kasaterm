# Closed panes: execution and recovery are separate

Ordinary pane close starts the undo grace immediately. The default is ten
seconds. Appearance → Window and panes sets the time limit for new closes.
Zero seconds disables shortcut-based undo for an ordinary close.
The GUI schedules a one-shot wakeup so a quiet or minimized app still expires it.

At close, all terminal tabs in the pane reject input. Local tasks receive one
interrupt request; a mirror never forwards that interruption to its source.
Claude's incoming-prompt/tool hook checks an app-socket-scoped close marker so
stale peer rosters cannot silently restart a closed student. Sender checks also
recognize the peer session name. Reopening removes the marker and input gate,
without replaying rejected messages or restarting canceled work automatically.

At expiry, owned local processes terminate explicitly even if a viewer retains
an Arc to the terminal. The recovery record remains in the bounded closed-pane
list and is saved across app restarts. After the shortcut expires, select the
record in Info to restore it. An explicit stash stays available until reopened
or discarded.

`KASATERM_CLOSED_GRACE_SECS` is the isolated-test override. The native regression
`KASATERM_AUTOCLOSEGRACE=1` covers input rejection, same-session early undo,
actual expiry, stash survival, serialized records and new-session late undo.
Always isolate session/settings/window/students/socket paths when running it.

Closing the last pane of a room normally leaves the room with a fresh shell.
A room opened on request (`window-new --on`, `/spawn-shell?window=new`, the phone)
closes with its last pane instead, and one undo brings the room back. The mark
moves to a remaining pane when others share the room and survives an app restart
(`requested_room` in the session leaf). The only room and the "keep the room"
last-tab setting are respected. `app/kasaterm/src/requested_shells/tests/native.py`
covers this in an isolated app.

App relaunch helpers must be one-shot and must not be installed as persistent
restart jobs. Do not restart production apps as part of this verification.
