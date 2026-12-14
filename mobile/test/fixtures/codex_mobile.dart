import 'dart:convert';

import 'package:kasaterm_mobile/server.dart';

const syntheticCodexLabel = '[합성 QA · 실제 계정 아님]';
const codexToolCommand = 'flutter test test/codex_mobile_test.dart';
const codexLongReply =
    '로그인 상태와 데스크톱 연결 상태를 분리했습니다. '
    '같은 계정으로 로그인한 뒤 연결할 기기가 없으면 로그인 화면으로 되돌리지 않고 연결 대기 화면을 유지합니다. '
    '한글과 English가 섞인 긴 응답도 화면 너비에 맞춰 이어지며, '
    '위로 스크롤해 읽던 위치와 선택한 문장의 줄바꿈은 보존합니다.';

enum CodexScene { progress, complete, approval }

// Field names mirror http.rs term_panes_handler; character/name is optional.
Map<String, Object?> codexPaneJson(CodexScene scene) => {
  'id': '%7',
  'name': null,
  'slug': null,
  'harness': 'codex',
  'title': '모바일 계정 연결 검증',
  'window': 0,
  'cwd': '/workspace/kasa',
  'status': switch (scene) {
    CodexScene.progress => 'working',
    CodexScene.complete => 'idle',
    CodexScene.approval => 'waiting',
  },
  'kind': scene == CodexScene.approval ? 'permission' : null,
  'waiting_for': scene == CodexScene.approval ? codexToolCommand : null,
  'doing': scene == CodexScene.progress ? 'exec_command flutter test' : null,
  'idle_secs': scene == CodexScene.complete ? 12 : null,
  'model': 'gpt-5.6-sol',
  'model_label': 'GPT-5.6 Sol 1M',
  'effort': 'xhigh',
  'effort_label': 'xhigh',
  'context_pct': 16,
  'branch': 'main',
  'session': null,
  'background': <String>[],
  'subagents': <String>[],
};

Pane codexPane(CodexScene scene) => Pane.fromJson(codexPaneJson(scene));

// Menu marker/labels come from input.rs codex_live_choices_are_distinct_from_history_above_the_composer.
const codexApprovalRows = [
  syntheticCodexLabel,
  'Would you like to run the following command?',
  '',
  '  Reason: Run the focused mobile checks.',
  '  \$ flutter test test/codex_mobile_test.dart',
  '',
  '› 1. Yes, proceed (y)',
  '  2. No, and tell Codex what to do differently (esc)',
  '',
  '  Press enter to confirm or esc to cancel',
];

// Codex rust-v0.172.0: request_user_input_hidden_options_footer and
// workspace_member_usage_limit_prompt rendering snapshots (trailing spaces omitted).
const codexQuestionRows = [
  '  Question 1/1 (1 unanswered)',
  '  What would you like to do next?',
  '',
  '    2. Run tests      Pick a crate and run its tests.',
  '    3. Review a diff  Summarize or review current changes.',
  '  › 4. Refactor       Tighten structure and remove dead code.',
  '',
  '  option 4/5 | tab to add notes | enter to submit answer | esc to interrupt',
];

const codexLimitRows = [
  '  Usage limit reached',
  '  Request a limit increase from your owner to continue using codex. Request increase?',
  '',
  '',
  '  1. Yes (y)',
  '› 2. No (default) (n)',
  '',
  '  enter select · esc back',
];

// Codex 0.177.4 request_user_input_async, read from a live pane on 2026-12-14 (trailing spaces omitted).
// Turn running, questions folded in the queue above the composer.
const codexQueueFoldedRows = [
  '? Pick a fruit',
  '',
  '  • Apple',
  '  • Banana',
  '',
  '? Pick a pet',
  '',
  '  • Cat',
  '  • Dog',
  '',
  '? Any comment?',
  '',
  '• Working (14s • esc to interrupt)',
  '',
  '• Queued follow-up inputs',
  '  ? 3 questions · 19s',
  '    ⇧← to answer',
  '',
  '',
  '› Ask Codex to do anything',
  '',
  '  GPT-6.1-Sol high · /private/tmp/q',
  '  ← for agents · ? for shortcuts',
];

const _codexQueueWorking = ['• Working (24s • esc to interrupt)', '', '• Queued follow-up inputs', '', ''];

// ⇧← opened the queue on its first question.
const codexQueueFruitRows = [
  ..._codexQueueWorking,
  '  1 of 3',
  '  Pick a fruit',
  '',
  '  › 1. Apple',
  '    2. Banana',
  '    3. Other',
  '',
  '  enter submit   ⌃] skip   ⇧→ main prompt   ⇧← next question',
];

const codexQueuePetRows = [
  ..._codexQueueWorking,
  '  2 of 3',
  '  Pick a pet',
  '',
  '  › 1. Cat',
  '    2. Dog',
  '    3. Other',
  '',
  '  enter submit   ⌃] skip   ⇧→ prev question   ⇧← next question',
];

// A question without options is one text slot.
const codexQueueCommentRows = [
  ..._codexQueueWorking,
  '  3 of 3',
  '',
  '  Any comment?',
  '',
  '  Type your answer',
  '',
  '  enter submit   ⌃] skip   ⇧→ prev question',
];

const codexQueueLongTitle =
    '모델 학습 계획 승인: Qwen3-4B(LoRA r16, 1,180만) + Qwen3-TTS 1.7B(LoRA r16, 640만). '
    '직접 작성한 대화 데이터와 사용 권한이 확보된 새 목소리로 진행할까? 기존 캐릭터 성우 음성은 별도 권한 확인이 필요해.';

// One question left: no `k of N` line, cursor on Other (drawn dim as a typing placeholder). The title wraps at
// the fixture's 96 columns.
const codexQueueLongRows = [
  ..._codexQueueWorking,
  '  $codexQueueLongTitle',
  '',
  '    1. 오리지널 데이터로 계획 승인',
  '    2. 권한 확보된 기존 자료 사용 (출처 알려주기)',
  '    3. 학습은 보류하고 운영 개선 먼저',
  '  › 4. Other',
  '',
  '  enter submit   ⌃] skip   ⇧→ main prompt',
];

/// Rollout lines of one `request_user_input_async` call asking fruit, pet and comment (envelope as written by
/// Codex 0.177.4). [answered] replies to the fruit question from the queue; [then] follows as raw lines.
String codexQueueRollout({bool answered = false, List<Map<String, Object?>> then = const []}) {
  Map<String, Object?> event(String type, Map<String, Object?> payload) =>
      {'timestamp': '2026-12-14T13:57:00Z', 'type': type, 'payload': payload};
  Map<String, Object?> said(String type, String text, [Map<String, Object?> extra = const {}]) => event('event_msg', {
        'type': 'item_completed',
        'item': {
          'type': type,
          'content': [
            {'type': type == 'UserMessage' ? 'text' : 'Text', 'text': text},
          ],
          ...extra,
        },
      });
  const questions = [
    {'title': 'Pick a fruit', 'options': ['Apple', 'Banana']},
    {'title': 'Pick a pet', 'options': ['Cat', 'Dog']},
    {'title': 'Any comment?', 'options': <String>[]},
  ];
  return [
    said('UserMessage', '과일·동물·한마디를 물어봐 줘'),
    event('response_item', {
      'type': 'function_call',
      'name': 'request_user_input_async',
      'arguments': jsonEncode({'questions': questions}),
      'call_id': 'call_q',
    }),
    said('AgentMessage', 'Pick a fruit\n- Apple\n- Banana\n\nPick a pet\n- Cat\n- Dog\n\nAny comment?',
        {'phase': 'final_answer', 'delivery': 'async', 'questions': questions}),
    event('response_item', {'type': 'function_call_output', 'call_id': 'call_q', 'output': '{"accepted":true}'}),
    if (answered)
      said('UserMessage', codexQueueReply('Pick a fruit', 'Banana', 'call_q', 0)),
    ...then,
  ].map(jsonEncode).join('\n');
}

String codexQueueReply(String question, String answer, String call, int index) =>
    '<send_user_message_question_reply>\n${jsonEncode([
      {
        'answer': answer,
        'question': question,
        'questionItemId': jsonEncode(['request_user_input_async', call, index]),
      },
    ])}\n</send_user_message_question_reply>';

List<String> codexTerminalRows(CodexScene scene) => switch (scene) {
  CodexScene.approval => codexApprovalRows,
  _ => [
    syntheticCodexLabel,
    'OpenAI Codex',
    'model: gpt-5.6-sol (xhigh)',
    'directory: /workspace/kasa',
    '',
    '› 모바일 로그인과 한글 응답을 확인해 주세요.',
    '',
    '• 계정 연결 경계와 한글 표시를 확인하고 있어요.',
    '• Ran $codexToolCommand',
    if (scene == CodexScene.progress) ...[
      '  └ Running the focused fixture checks',
      '',
      '• Working (2s • esc to interrupt)',
    ] else ...[
      '  └ 12 tests passed',
      '',
      '• $codexLongReply',
      '',
      '  확인: 계정 전환 · 줄바꿈 · 글자 선택',
      '',
      '› 다음 작업을 입력해 주세요',
    ],
    '',
    '  gpt-5.6-sol xhigh · main · kasa · never · Context 16% used',
  ],
};

// The envelope matches conversation_test.dart's Codex rollout fixture. All content is synthetic.
String codexRollout(CodexScene scene) {
  Map<String, Object?> event(String type, Map<String, Object?> payload) => {
    'timestamp': '2026-09-28T00:00:00Z',
    'type': type,
    'payload': payload,
  };
  return [
    event('event_msg', {
      'type': 'user_message',
      'message': '$syntheticCodexLabel\n모바일 로그인과 한글 응답을 확인해 주세요.',
    }),
    event('event_msg', {
      'type': 'agent_message',
      'message': '계정 연결 경계와 한글 표시를 확인하고 있어요.',
    }),
    event('response_item', {
      'type': 'function_call',
      'name': 'exec_command',
      'call_id': 'synthetic-call',
      'arguments': jsonEncode({'cmd': codexToolCommand}),
    }),
    if (scene == CodexScene.complete) ...[
      event('response_item', {
        'type': 'function_call_output',
        'call_id': 'synthetic-call',
        'output': jsonEncode({
          'output': '12 tests passed\n한글 줄바꿈 fixture 통과',
          'metadata': {'exit_code': 0},
        }),
      }),
      event('event_msg', {
        'type': 'agent_message',
        'message': '**완료**\n\n$codexLongReply\n\n- 계정 전환 검사 통과\n- 글자 선택 검사 통과',
      }),
    ],
  ].map(jsonEncode).join('\n');
}
