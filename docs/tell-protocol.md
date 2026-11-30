# Safe collaboration tell

`collab.tell` / `POST /collab/tell` accepts
`{message_id:"kt1.<unix-ms>.<unique-hex-nonce>", address:{machine_id,surface_key,surface_id,session_id,instance_id}, body,
policy:"queue"|"reject", ttl_seconds:3600, title?, notify?}`. (`policy:"person"` is set only by the conversation view input,
see "A person's message" below; `POST /collab/tell` refuses it.) Optional `title` (one line, at most 60 characters) is the
receiver's current work: once the message is `submitted`, the receiving machine renames that pane to it (pinned,
so the sidebar, pane header and board `title` all follow) and hands it to that pane's next turn-start hook, which
returns it as the UserPromptSubmit `sessionTitle` — Claude's own session name (`/resume`, agents list, the rename
slot on the input box) follows without typing `/rename` into the input. It is not part of the message identity. CLI:
`tell … --title "지금 일"`; `summon` sends `--name` or the brief's `목적:` line as the title. Local CLI `%N` is resolved once to
the current local address. Automated callers should supply the complete address
from the collaboration board. The receiver validates every identity component;
missing session or instance evidence never authorizes injection. Remote requests
use a known machine route, the existing HTTP authentication/origin guard, and the
same complete address. No Claude registry, peer socket, or attach is involved.
CLI accepts `tell [--id ID] --address '<JSON>' --stdin` and retains local `%N`. Options go between the target and
the body; an unknown `--option` there, or a known one after the body, is an error — an older CLI that did not know
`--title` sent `--title … --stdin` as the body and dropped the real one (2026-10-01). A body that begins with `--`
goes after `--`. Receivers reject a body that starts with `--title`, `--stdin`, `--id`, `--address` or `--force`
(after an optional `⟦sender⟧` marker), so a CLI too old to know an option fails loudly instead of delivering it. It also
accepts a name (`tell 이름 …`, `tell 이름@기계 …`, `tell %N@기계 …`): the CLI resolves it
against `board --all` (machine labels compare with any whitespace equal — macOS names use U+00A0) and refuses
ambiguous matches by listing the candidates. It records
each sent ID's address locally so `tell --status ID` works without `--address`.
It prints the ID before dispatch so a disconnected caller can inspect/retry that
same ID. An old server produces an unsupported-method error; there is no fallback.

Initial HTTP requests may proxy to a known remote machine; they are not forced
to be local-only. Routing uses `known_route(machine_id)` or a configured matching
machine ID, then validates the receiver's `scope=local` snapshot and, for tell,
the full pane address. Every forwarded tell/status request sets `local_only:true`;
it must terminate at the addressed receiver, which owns the receipt.

`collab.tell_status` / `POST /collab/tell/status` accepts `{message_id,address}`.
Receipts include the ID, exact address, body hash, state, reason, and timestamps.
`accepted` means durable private storage, `dispatching` means an attempt has begun,
`submitted` means body and Enter writes succeeded, `failed` means a definite
failure without submission, and `uncertain` means submission cannot be established.
None of these states means the model read the message. A repeated ID with a
different normalized body or address is rejected; an identical retry only returns
its receipt. Never automatically retry an uncertain receipt with a new ID.

Under queue policy, `dispatching` may return to `accepted` only when the last
check before the first write detects changed input/readiness and proves no bytes
were written. Once a write is attempted, uncertainty is never requeued or retried
automatically; reject policy fails instead of requeuing a zero-write deferral.

Bodies allow LF and TAB, normalize CRLF to LF, reject remaining C0/C1/DEL controls,
and are limited to 16 KiB. The fingerprint is FNV-1a-64, with exact body comparison
as the deduplication authority. Records are capped at 1,024 and 4 MiB (accepting
keeps 256 KiB free for later reason updates).
Receipts expire 24 hours after the issuance timestamp embedded in the ID. Their
storage is reclaimed, and IDs older than that window are permanently refused
with `receipt_expired`, so pruning never makes an old retry eligible to inject.
When a new message would exceed either cap, the receiver forgets finished receipts
(`submitted`, `failed`, `uncertain`) earliest-issued first. On 2026-11-10 one Mac
filled all 1,024 slots in 15 hours and refused every tell until the oldest aged out.
Before rewriting the ledger it durably records the latest forgotten issuance time
in `evicted-through` beside it; an unknown ID issued at or before that time is refused
with `receipt_expired`, so forgetting never makes a retry eligible to inject either.
`accepted` and `dispatching` records are never forgotten; storage holding only
those rejects new messages.
Queue TTL is at most one hour and never extends beyond receipt expiry.
Restarted dispatching records become uncertain. Expired or
replaced sessions are never retargeted. Queue policy is independent of readiness.

Delivery requires a live Claude/Codex PTY, full current identity,
an empty supported input prompt and no approval/question or IME composition. A Claude
receiver must also be resting with no earlier message to that pane still being taken.
A Claude pane whose in-session bridge mod is live (`docs/claude-mod-bridge.md`) is pasted into like any other.
From 2026-10-02 to 2026-10-06 such a pane got the message through the mod's `$.prompt.submit` instead. The engine
runs a plugin's prompt only once the session is idle, so a working pane held every message as `waiting:busy` until
its turn ended, and the receiver's transcript showed it under a "The kasaterm-bridge plugin sent a message" header.
A working Claude receiver defers the message as `waiting:busy`; its session takes it at the next tool boundary or
when the turn ends (Session take below). From 2026-10-06 to 2026-11-18 a
paste with Enter joined the running turn the way a person's mid-turn message does, but Claude queues such input
and submits everything queued as one prompt when the turn ends: several messages and the person's own text went
in as a single input, and a tool run was cut off ("Request interrupted"). For the same reason one pane takes one
message at a time: after an Enter the next message to that pane waits until the receiver is seen working and
then resting, or 15 s pass without it starting. Approval/question screens defer it until the selection UI is gone.

A working Codex receiver gets the message right away. Codex adds an Enter during a turn to that running turn as its
own input (steer) rather than merging queued inputs at the end, so neither the turn nor an earlier message holds it.
Codex has no session-take hook, so from 2026-11-18 to 2026-12-01 a message to a working Codex pane waited for the
whole turn as `waiting:busy`, while the same message to a working Claude pane went in at the next tool boundary.

A person's message (`policy:"person"`) is the exception. `POST /term/chat-send` — the conversation view on the phone
or on a mirroring machine, and the notification reply field — sends what a person typed. That message does not
wait for the turn to end, and it does not wait behind earlier messages still being taken. It is pasted into a working
pane the way the person's own typing would be: Claude puts it in its queue (the phone shows it as 「예약」), and Codex
adds it to the running turn. It also goes ahead of notes already waiting for that pane, and the session-take hooks
leave it to the input box so the transcript records it as the person's turn. A draft, recent typing, IME composition
and approval/question screens still defer it. From 2026-11-18 to 2026-11-27 it waited like a note: the phone showed
「보내는 중」 for a whole Codex turn (14 minutes), the person typed the same words in the phone terminal, and the
held copy went in again when the turn ended.

Screen menu options require a separator after their numbered dot (`1. Yes`); decimals
such as `1.1000배` or `6.2px` are draft text. Claude can put those numbers immediately
after `❯` when a long pasted report scrolls inside a small input box. Treating them as
menu options withheld Enter and left subsequent messages queued until a person submitted
the first report (2026-10-27, Claude Code 2.1.309 at 59 columns and 24–29 rows).

A draft holds the message until the input box is empty, and so does a keystroke in the
last 3 s. From 2026-10-15 to 2026-11-18 the receiver instead stashed a Claude draft with
Claude's own stash key (`chat:stash`, Ctrl+S), pasted, submitted and let Claude restore the
draft; a person who paused mid-sentence for more than 0.3 s lost the turn to the message
and saw their input and a running tool interrupted. Any IME composition is preserved and
the message remains queued.
The screen decides whether the input is empty. A keystroke that is not a separate
Enter marks a draft that is trusted for 5 seconds only (the echo or an image
attachment lands well inside that); after that the screen is authoritative. Mouse
reports never mark a draft. Before this, the mark cleared only on Enter, so one Esc,
Ctrl+C, arrow or click held every later message until the 15-minute expiry while
the input box was visibly empty — 21 of 61 messages on one machine in a day.

Each deferral writes a specific reason, `waiting:<word> — …`, with `<word>` one of
`draft` (input box has text), `typing` (keystroke in the last 3 s), `composition`,
`approval`, `closed`, `paste_mode`, `identity` or `busy` (a Claude receiver mid-turn, or the previous
message to that pane not yet taken).
Messages to one pane go in order and only the oldest is examined; a deferral copies its
reason onto the messages queued behind it on that pane, so every receipt, the sender
notice and the waiting count tell the same story. Before this, a later message kept its
`stored; waiting for safe empty input` until its turn and looked like it had taken
another path (2026-10-06: a name tell said `waiting:busy`, an address tell sent two
seconds later to the same pane still said `stored`, and its sender notice blamed an
old receiver). The CLI prints the reason in Korean with
the expiry time. Its first two lines (target, receipt ID) are the same whether the message waits or went in, so the
third line `tell: …` starts with `대기, 아직 안 들어갔다` until it goes in, and says only the hand-off is confirmed
when the status lookup fails; a sender read the first two lines as delivery on 2026-12-01. The receiving pane draws nothing for a deferral; the receipt is the
record. Its `쪽지 N 대기` label on the input box border was removed on 2026-10-15
together with the Claude draft hold it mostly announced.

Queue TTL defaults to 3600 s, the maximum. On 2026-10-01 a day of receipts had
21 of 61 messages expire at the old 900 s; the cause was the Enter-only draft mark
above, and the late deliveries were released at the moment someone pressed Enter.
What remains is a person's real draft or an approval screen, which lasts as long
as that person is away, and 9 of the 21 were completion reports whose meaning does
not age. Waiting is visible in the receipt, so the longer queue does not hide anything.

`notify:{surface,label}` is accepted only on the local socket (the CLI adds the
sender's `$KASATERM_PANE_ID`; never with `--api`). The sending app removes it before
routing and watches the receipt every 20 s. It never puts anything into the sender
pane as a prompt: those notices (`[쪽지 대기]` after 2 minutes queued, `[쪽지 못 감]`,
`[쪽지 확인 못 함]`) were submitted turns, and on 2026-10-06 they woke senders several
times an hour mid-work. Waiting and `uncertain` stay in the receipt (`tell --status`).
Only `failed` (dropped) is shown, as a
20 s toast in the sender pane through its connection mod (`/claude-mod/notices`,
`docs/claude-mod-bridge.md`): `쪽지 못 감 → <receiver> — <why>. «<first line>»`.
A toast leaves the transcript and the model untouched, so no turn starts. A status
line entry was not used because it stays until something clears it and no one owns
that; a board mark was not used because board changes stream to `board-watch`
subscribers, often Monitor-driven sessions, which would move the wake-up elsewhere.
A sender without the mod (codex, claude without it) gets no notice; the receipt is
the record. `submitted` and `uncertain` end the watch silently.
A guarded
input revision detects intervening writes between paste and Enter. Input is never
cleared — a Claude draft is only stashed by Claude itself, above; `--force` cannot bypass the checks. A delayed Enter also rechecks the
session, receiver process and prompt.

Enter follows a paste only once the paste is seen inside the input box: the first or
the last 24 non-whitespace characters of the body, or a harness's collapsed-paste
marker (`[Pasted text #`, `[...Truncated text #`, Codex `[Pasted Content`), compared
with whitespace removed so wrapping cannot split them. The tail matters in narrow
panes: Claude shows only the last lines of a long input, around the cursor, so a
395-character body in a 52-column pane had its head scrolled out of view and a
head-only check withheld Enter with the whole body sitting in the box (2026-10-05:
21 of 35 receipts on one machine were withheld, and each leftover body then held the
next message as `waiting:draft`). While the input revision is unchanged the receiver
waits up to 15 s for the echo, because a freshly started Claude drew its first paste
0–15 s late (an idle pane with history draws it in 0.1–0.4 s); a person's keystrokes
for that pane are held meanwhile and replayed in order afterwards. The identity is
proven again once the echo is seen. A proof that is late (older than 1 s when the GUI
judges it) or that found the proof workers busy is renewed instead of withholding the
pasted body; a changed identity, changed input, approval screen or expiry still
withholds at once.

Claude identity must match the live command's
full session UUID. Codex must expose exactly one matching root rollout through
its current open files; ambiguous or unavailable evidence defers no guess.
The receiver holds an exclusive storage lock to prevent another process from
overwriting live receipts. Unmanaged standalone background Claude sessions are unsupported.
Local injection into standalone managed web PTYs also remains unsupported until
full conversation and IME/input evidence is available. These restrictions do not
prevent a standalone or Windows sender from forwarding a complete remote address
to a known supported receiver. Remote routing runs before local injection/storage
checks. POSIX receipt storage enforces private permissions. Windows local receipt
storage requires the process token's user SID as owner and a protected DACL with
exactly one allow ACE for that user. New directories, locks and data files receive
that security descriptor at creation; existing objects are checked through open
handles. Reparse points, missing or broad DACLs and another owner are refused.
An existing non-private directory is never repaired in place, because changing
its inheritable ACEs could also change unrelated children. The receiver keeps the
verified directory handle open without delete sharing to prevent replacement,
and an exclusive file lock prevents a second receiver. Saves use a private
temporary file and replacement, checking the destination before and after the
write; failures do not fall back to unprotected storage. Windows does not perform
the POSIX directory fsync. These storage checks do not bypass the separate live
identity and input-readiness checks above.

## Session take (세션이 받아 가기)

A waiting message no longer has to wait for the input box. A Claude receiver takes it
itself from two hooks the pane already runs, without the GUI writing a byte:

- Between tools: the PostToolUse hook (`kasaterm-steer-hook.sh`) runs `kasaterm-cli turn tool`.
  A taken message comes back as `additionalContext`, so a working receiver reads it at its
  next tool boundary instead of `waiting:busy` until the turn ends.
- At the end of a turn: the Stop hook (`kasaterm-turn.sh end`) runs `kasaterm-cli turn end`.
  A taken message comes back as `{"decision":"block","reason":…}`, so the turn goes on with
  it; the app does not count that turn as ended. This also covers a receiver whose input
  box holds a person's draft when its turn ends — the draft stays where it is.

Both carry a `systemMessage` (`쪽지를 입력칸 대신 세션이 받았어요 — <first line>`) so a
person watching the pane sees the arrival; `additionalContext` itself is not drawn.
Claude Code 2.1.326 shows it as `PostToolUse:<tool> says: …` or `Stop says: …`; a Stop block
also raises its own `stop hook reported a problem` notice, which is Claude Code's wording
for any blocked stop, not a failure (checked 2026-11-18 with a real session: the model
answered from the tool-boundary context and continued the blocked turn with the message).

`surface.turn` with phase `tool` or `end` calls `Backend::tell_take`
(`tell_service::take_for_session`). It takes the oldest `accepted` message for that pane,
only when no message to the pane is `dispatching` (a paste in flight finishes on its own
path) and only when the pane's live identity equals the message address and receiving
process and the harness is Claude. Codex receivers keep the paste path. The take is
`accepted → dispatching → submitted` under the ledger lock, so the GUI scheduler and the
hook never deliver one message twice: whichever moves it to `dispatching` first owns it.
The receipt reason says `handed to the session through its <tool|end> hook, not the input
box`. One message per hook call keeps the order; the next waits for the next boundary.
A tell `title` still renames the pane; Claude's own session name follows only on the paste
path (it is set by the turn-start hook).

A harness command (`/rename <title>`, `/compact`: a body that starts with `/name` followed by
a space or the end, `tell::is_slash_command`) is never taken. Handed to the session, it is
read as prose and runs nothing. It stays `accepted` for the idle paste, and messages behind
it wait their turn after it, so `rename-window` on a working Claude pane renames it once
the turn ends. A path such as `/Users/…` is prose and is taken as usual.

An idle receiver with a draft and no turn running has no hook to run. That message waits
as `waiting:draft` as before and is taken by the next turn's first tool or its end.

## Native integration fixture

`app/kasaterm/tests/fixtures/tell_harness.rs` is a byte-recording fake harness
whose executable must be named `claude` or `codex`; it is not an external
`PtySession` with missing process metadata. The executable and fixture directory
must share a fresh temporary `kasaterm-board-*` root.
Create `ALLOW_TELL_FIXTURE` there and launch it inside an isolated native app pane
with `--session-id <full UUID> --fixture-dir <directory>`. The normal process tree
recognizes either executable. Claude identity uses that command-line UUID;
Codex keeps one root rollout file open with matching CLI session metadata.
Bind the created transcript through the existing transcript-binding API:
`<UUID>.jsonl` for Claude, `rollout-2026-09-16T00-00-00-<UUID>.jsonl` for Codex.
Both modes keep that file open and use their own empty bracketed-paste prompt.

Read the address from the real `collab.snapshot` response and pass that unchanged
to `collab.tell`. Inspect both receipt transitions and `input.bin`/`submitted.json`:
accepted alone is insufficient; `submitted` must accompany one recorded Enter and
the exact body. Reusing the same ID must not increase the submit count. `state.txt`
selects states including `busy`, `approval`, `question`, `draft`,
`draft-multiline`, `attachment`, `attachment-below`, `placeholder-draft`, and
`quit-after-paste`. Busy must submit; approval/question/draft/attachment states
must retain an accepted receipt and no injected bytes. `boxed-draft` draws the draft
inside Claude's bordered box: the Claude fixture takes Ctrl+S as a stash, shows the empty
box under `› stashed`, and restores the draft after the next Enter (`stash`·`restore`
events), so a message must be submitted there with the draft back afterwards;
`boxed-stash-held` already shows `› stashed` and must stay queued with no bytes. Changing the fixture state
back to busy permits delivery. `quit-after-paste` exits after paste and must
result in uncertain without automatic reinjection.
`scrolled-input` shows only the pasted body's lines after its first line, with the
composer marker on the first visible line. Send a report whose second line starts
with `1.1000` or `6.2px`, then four follow-ups: all five must submit exactly once and
leave an empty composer. `approval-after-paste` opens a real numbered menu after the
first write; it must still withhold Enter and leave an uncertain receipt.
Restarting a different fixture process in the seat must invalidate the old queue.
This exercise uses the normal Backend, GUI event loop and managed PTY without
adding a test bypass to production identity or input checks. No real account,
model executable, transcript directory, application instance or CLI is involved.
