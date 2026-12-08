#!/bin/bash
# PostToolUse 훅 — steer 큐 파일을 additionalContext 로 넘긴다.
# busy 에이전트도 다음 tool call 경계에서 받아 간다. tell 은 여기로 받지 않는다 — 입력칸에 붙여넣는다.
PANE="${KASATERM_PANE_ID:-}"
[ -z "$PANE" ] && exit 0
slug=$(pwd | sed 's#[/.]#-#g')${KASATERM_ROOM:+__room_$KASATERM_ROOM}
ENC="${PANE//%/_pane_}"
STEER="/tmp/kasaterm-collab/$slug/steer/${ENC}.txt"
[ -f "$STEER" ] || exit 0
MSG=$(cat "$STEER" 2>/dev/null)
[ -z "$MSG" ] && { rm -f "$STEER"; exit 0; }
rm -f "$STEER"
python3 -c "
import json, sys
msg = sys.argv[1]
print(json.dumps({'hookSpecificOutput': {'additionalContext': msg}}, ensure_ascii=False))
" "$MSG"
exit 0
