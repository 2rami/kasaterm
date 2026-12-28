import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/conversation.dart';

import 'fixtures/preview_question.dart';


String lines(List<Map<String, Object?>> events) =>
    '${events.map(jsonEncode).join('\n')}\n';

Map<String, Object?> user(Object content, {bool meta = false}) => {
  'type': 'user',
  'sessionId': 's1',
  'timestamp': '2026-09-25T01:00:00Z',
  'isMeta': ?(meta ? true : null),
  'message': {'role': 'user', 'content': content},
};

Map<String, Object?> assistant(List<Object> blocks) => {
  'type': 'assistant',
  'sessionId': 's1',
  'timestamp': '2026-09-25T01:00:05Z',
  'message': {'role': 'assistant', 'content': blocks},
};

void main() {
  test('all emitted report states retain the sender in live, queued, Codex and archived history', () {
    for (final mark in ['완료', '실패', '막힘', '재시작 필요', '승인 필요']) {
      final report = '[$mark] 시모(%13) — 끝난 것: 검사 완료.\n남은 것: 최종 판단.';
      final events = [
        user(report),
        {'type':'queue-operation', 'operation':'enqueue', 'content':report},
        {'type':'event_msg', 'payload':{'type':'user_message', 'message':report}},
        user('The kasaterm-bridge plugin sent a message:\n$report'),
      ];
      for (final archived in [false, true]) {
        for (final event in events) {
          final c = Conversation(archived: archived);
          final echo = c.echo('검사 완료');
          c.apply(lines([event]), reset:true, next:100);
          final bubble = c.items.whereType<ChatBubble>().single;
          expect(bubble.mine, isFalse, reason:'$mark: $event');
          expect(bubble.from, '시모');
          expect(bubble.via, '$mark 보고');
          expect(bubble.text, '끝난 것: 검사 완료.\n남은 것: 최종 판단.');
          expect(c.echoes, contains(echo));
        }
      }
      expect(relayedMessage('[$mark] (%13) — 이름 없음')?.name, '%13');
      expect(relayedMessage('[$mark] 표시만 적은 말'), isNull);
      expect(relayedMessage('[$mark] 사람(13번) — 일반 문장'), isNull);
    }
    expect(relayedMessage('[미정] 시모(%13) — 알 수 없는 표식'), isNull);
    final remote = relayedMessage('⟦나기@맥미니⟧ 다른 기기에서');
    expect((remote?.name, remote?.via, remote?.body), ('나기', '맥미니 쪽지', '다른 기기에서'));
    expect(relayedMessage('승인 필요 시모(%13) — 괄호 없는 표식'), isNull);
  });

  test('queued tell and Codex delivery retain the sender without settling my echo', () {
    final c = Conversation();
    final echo = c.echo('report');
    c.apply(lines([
      {'type':'queue-operation','operation':'enqueue','content':'⟦나기⟧ report'},
      {'type':'queue-operation','operation':'enqueue','content':'my words'},
      {'type':'event_msg','payload':{'type':'user_message','message':'⟦쿠모⟧ report'}},
    ]), reset: true, next: 10);
    final bubbles = c.items.cast<ChatBubble>();
    expect(bubbles.map((b) => b.mine), [false, true, false]);
    expect(bubbles.map((b) => b.from), ['나기', null, '쿠모']);
    expect(bubbles.first.queued, isTrue);
    expect(bubbles.first.text, 'report');
    expect(c.echoes, contains(echo));
    c.apply(lines([{'type':'queue-operation','operation':'remove'}]), reset:false, next:20);
    expect(bubbles.first.from, '나기');
    expect(bubbles.first.queued, isFalse);
  });

  test('claude 대화: 말풍선·도구 짝·주입 숨김', () {
    final c = Conversation();
    c.apply(
      lines([
        user('<system-reminder>숨겨라</system-reminder>빌드 돌려줘'),
        user('Base directory for this skill: …', meta: true),
        assistant([
          {'type': 'thinking', 'thinking': '먼저 확인'},
          {'type': 'text', 'text': '돌릴게요'},
          {
            'type': 'tool_use',
            'id': 't1',
            'name': 'Bash',
            'input': {'command': 'cargo build', 'description': '빌드'},
          },
        ]),
        user([
          {'type': 'tool_result', 'tool_use_id': 't1', 'content': 'ok'},
        ]),
        user('This session is being continued from a previous conversation…'),
        user('[Request interrupted by user]'),
      ]),
      reset: true,
      next: 100,
    );
    final kinds = c.items.map((e) => e.runtimeType).toList();
    expect(kinds, [
      ChatBubble,
      ChatThinking,
      ChatBubble,
      ChatTool,
      ChatInterrupted,
    ]);
    final first = c.items.first as ChatBubble;
    expect(first.mine, isTrue);
    expect(first.text, '빌드 돌려줘');
    final tool = c.items[3] as ChatTool;
    expect(tool.summary, '빌드');
    expect(tool.result, 'ok');
    expect(c.offset, 100);
  });

  test('앞 쪽을 붙이면 뒤 쪽 도구 결과가 앞 쪽 호출과 짝을 찾고 자리는 그대로다', () async {
    final c = Conversation();
    c.apply(
      lines([
        user([
          {'type': 'tool_result', 'tool_use_id': 't9', 'content': 'done'},
        ]),
        assistant([{'type': 'text', 'text': '끝났어요'}]),
      ]),
      reset: true,
      next: 900,
      source: 'one.jsonl',
    );
    c.apply(lines([user('다음 할 일')]), reset: false, next: 950, source: 'one.jsonl');
    expect(c.items.whereType<ChatTool>(), isEmpty);
    await c.prependArchive(lines([
      user('빌드 돌려줘'),
      assistant([
        {'type': 'tool_use', 'id': 't9', 'name': 'Bash', 'input': {'command': 'make', 'description': '빌드'}},
      ]),
    ]));
    final texts = c.items.whereType<ChatBubble>().map((b) => b.text).toList();
    expect(texts, ['빌드 돌려줘', '끝났어요', '다음 할 일']);
    expect(c.items.whereType<ChatTool>().single.result, 'done');
    expect(c.offset, 950);
    expect(c.source, 'one.jsonl');
    await c.prependArchive(lines([user('맨 처음 말')]));
    expect(c.items.whereType<ChatBubble>().map((b) => b.text).first, '맨 처음 말');
    expect(c.items.whereType<ChatBubble>().length, 4, reason: '앞서 붙인 쪽을 두 번 펴지 않는다');
  });

  test('앞 쪽을 따로 펴는 사이 덧붙은 줄은 남고, 그 사이 대화가 갈리면 앞 쪽을 버린다', () async {
    final c = Conversation();
    c.apply(lines([user('둘째 말')]), reset: true, next: 900, source: 'one.jsonl');
    final pending = c.prependArchive(lines([user('첫째 말')]));
    c.apply(lines([user('셋째 말')]), reset: false, next: 960, source: 'one.jsonl');
    expect(await pending, isTrue);
    expect(c.items.whereType<ChatBubble>().map((b) => b.text), ['첫째 말', '둘째 말', '셋째 말']);
    expect(c.offset, 960);

    final stale = c.prependArchive(lines([user('옛 대화의 앞')]));
    c.apply(lines([user('새 대화')]), reset: true, next: 40, source: 'two.jsonl');
    expect(await stale, isFalse);
    expect(c.items.whereType<ChatBubble>().map((b) => b.text), ['새 대화']);
    expect((c.offset, c.source), (40, 'two.jsonl'));
  });

  test('이어 받은 조각이 앞의 도구를 채우고, 세션이 바뀌면 거절한다', () {
    final c = Conversation();
    c.apply(
      lines([
        assistant([
          {
            'type': 'tool_use',
            'id': 't1',
            'name': 'Read',
            'input': {'file_path': '/a/b/hub.dart'},
          },
        ]),
      ]),
      reset: true,
      next: 10,
    );
    final v = c.version;
    expect(
      c.apply(
        lines([
          user([
            {
              'type': 'tool_result',
              'tool_use_id': 't1',
              'content': [
                {'type': 'text', 'text': 'body'},
              ],
              'is_error': true,
            },
          ]),
        ]),
        reset: false,
        next: 20,
      ),
      isTrue,
    );
    final tool = c.items.single as ChatTool;
    expect(tool.summary, 'hub.dart');
    expect(tool.error, isTrue);
    expect(c.version, greaterThan(v));

    final other = {...user('새 세션'), 'sessionId': 's2'};
    expect(c.apply(lines([other]), reset: false, next: 30), isFalse);
  });

  test('슬래시 명령·출력·예약·쪽지·질문 답', () {
    final c = Conversation();
    c.apply(
      lines([
        user(
          '<command-name>/model</command-name><command-args>opus</command-args>',
        ),
        user(
          '<local-command-stdout>Set model to \x1b[1mOpus\x1b[0m</local-command-stdout>',
        ),
        {
          'type': 'queue-operation',
          'operation': 'enqueue',
          'content': '끝나면 커밋',
          'timestamp': '2026-09-25T01:01:00Z',
        },
        user('<teammate-message teammate_id="나기">다 했어요</teammate-message>'),
        assistant([
          {
            'type': 'tool_use',
            'id': 'q1',
            'name': 'AskUserQuestion',
            'input': {
              'questions': [
                {'question': '어디에 둘까?'},
              ],
            },
          },
        ]),
      ]),
      reset: true,
      next: 1,
    );
    expect((c.items[0] as ChatCommand).name, '/model');
    expect((c.items[1] as ChatOutput).text, 'Set model to Opus');
    final queued = c.items[2] as ChatBubble;
    expect(queued.queued, isTrue);
    expect((c.items[3] as ChatBubble).from, '나기');
    expect((c.items[3] as ChatBubble).via, '쪽지');
    expect(groupRows(c.items).whereType<ChatAnswered>(), isEmpty);

    c.apply(
      lines([
        {'type': 'queue-operation', 'operation': 'dequeue'},
        user([
          {
            'type': 'tool_result',
            'tool_use_id': 'q1',
            'content': 'User has answered your questions: "어디에 둘까?"="위". ',
          },
        ]),
      ]),
      reset: false,
      next: 2,
    );
    expect(c.items.contains(queued), isFalse);
    final answered = groupRows(c.items).whereType<ChatAnswered>().single;
    expect(answered.pairs, [('어디에 둘까?', '위')]);
  });

  test('예약은 글로 짝짓는다 — 꺼내지지 않은 알림이 앞에 있어도 답한 말이 대기로 남지 않는다', () {
    Map<String, Object?> q(String op, [String? content]) =>
        {'type': 'queue-operation', 'operation': op, 'content': ?content};
    const note = '<task-notification>\n<task-id>b1</task-id>\n</task-notification>';
    final c = Conversation();
    c.apply(
      lines([
        q('enqueue', note),
        q('enqueue', '8빼고 다해줘 ⟦폰⟧'),
        q('dequeue'),
        user('8빼고 다해줘 ⟦폰⟧'),
        q('enqueue', '8은 다시 설명해줘 ⟦폰⟧'),
        q('remove', '8은 다시 설명해줘 ⟦폰⟧'),
        q('enqueue', '끝나면 커밋'),
      ]),
      reset: true,
      next: 1,
    );
    final mine = c.items.whereType<ChatBubble>().where((b) => b.mine).toList();
    expect(mine.map((b) => (b.text, b.queued)), [
      ('8빼고 다해줘 ⟦폰⟧', false),
      ('8은 다시 설명해줘 ⟦폰⟧', false),
      ('끝나면 커밋', true),
    ]);

    // 큐 기록을 놓쳐도 같은 글의 정식 턴이 오면 대기 말풍선을 거둔다.
    c.apply(lines([user('끝나면 커밋')]), reset: false, next: 2);
    final after = c.items.whereType<ChatBubble>().where((b) => b.text == '끝나면 커밋').toList();
    expect(after.map((b) => b.queued), [false]);
  });

  // 1×1 PNG — 사진 자리만 확인한다.
  const png =
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=';
  Map<String, Object?> photo() => {
    'type': 'image',
    'source': {'type': 'base64', 'media_type': 'image/png', 'data': png},
  };

  test('사진 든 말: 자리표 대신 사진, 사람이 친 「(사진)」은 남는다', () {
    final c = Conversation();
    c.apply(
      lines([
        user([
          {'type': 'text', 'text': '[Image #1] [Image #2] 경로가 안 보여'},
          photo(),
          photo(),
        ]),
      ]),
      reset: true,
      next: 1,
    );
    final b = c.items.single as ChatBubble;
    expect(b.images, hasLength(2));
    expect(b.text, '경로가 안 보여');
  });

  test('도구가 연 그림은 그 도구에 붙고, 데이터 없이 온 그림은 수만 센다', () {
    final c = Conversation();
    c.apply(
      lines([
        {
          'type': 'assistant',
          'message': {'content': [{'type': 'tool_use', 'id': 'r1', 'name': 'Read', 'input': {'file_path': '/w/a.png'}}]},
        },
        user([
          {'type': 'tool_result', 'tool_use_id': 'r1', 'content': [
            photo(),
            {'type': 'text', 'text': '1×1'},
            {'type': 'image', 'source': {'type': 'base64', 'media_type': 'image/png'}},
          ]},
        ]),
      ]),
      reset: true,
      next: 1,
    );
    final tool = c.items.single as ChatTool;
    expect((tool.images.length, tool.omittedImages, tool.result), (1, 1, '1×1'));
  });

  test('자리로 온 그림은 도구에도 보낸 말에도 붙고 사진 표식을 지운다', () {
    Map<String, Object?> at(int n) => {'type': 'image', 'source': {'at': 4096, 'n': n}};
    final c = Conversation();
    c.apply(
      lines([
        {
          'type': 'assistant',
          'message': {'content': [{'type': 'tool_use', 'id': 'r1', 'name': 'Read', 'input': {'file_path': '/w/a.png'}}]},
        },
        user([{'type': 'tool_result', 'tool_use_id': 'r1', 'content': [at(0)]}]),
        user([{'type': 'text', 'text': '[Image #1] 이거'}, at(1)]),
      ]),
      reset: true,
      next: 1,
    );
    final tool = c.items.first as ChatTool, said = c.items.last as ChatBubble;
    expect((tool.images.single.at, tool.images.single.n, tool.images.single.bytes), (4096, 0, null));
    expect((said.text, said.images.single.n, said.omittedImages), ('이거', 1, 0));
  });

  test('Codex 가 연 그림도 그 도구에 붙는다', () {
    final c = Conversation();
    c.apply(
      lines([
        {'type': 'response_item', 'payload': {'type': 'function_call', 'name': 'view_image', 'call_id': 'v1', 'arguments': '{"path":"/w/a.png"}'}},
        {'type': 'response_item', 'payload': {'type': 'function_call_output', 'call_id': 'v1', 'output': [
          {'type': 'input_image', 'image_url': 'data:image/png;base64,$png'},
        ]}},
      ]),
      reset: true,
      next: 1,
    );
    expect(c.items.whereType<ChatTool>().single.images, hasLength(1));
  });

  test('작업 중에 보낸 말의 사진은 흡수 첨부에서 붙는다', () {
    final c = Conversation();
    c.apply(
      lines([
        {
          'type': 'queue-operation',
          'operation': 'enqueue',
          'content': '[Image #4] 사진은 왜 (사진)임',
          'timestamp': '2026-09-25T01:01:00Z',
        },
      ]),
      reset: true,
      next: 1,
    );
    final b = c.items.single as ChatBubble;
    expect(b.queued, isTrue);
    expect(b.text, '(사진) 사진은 왜 (사진)임');
    c.apply(
      lines([
        {'type': 'queue-operation', 'operation': 'remove'},
        {
          'type': 'attachment',
          'attachment': {
            'type': 'queued_command',
            'prompt': [
              {'type': 'text', 'text': '[Image #4] 사진은 왜 (사진)임'},
              photo(),
            ],
          },
        },
      ]),
      reset: false,
      next: 2,
    );
    expect(c.items.single, same(b));
    expect(b.queued, isFalse);
    expect(b.images, hasLength(1));
    expect(b.text, '사진은 왜 (사진)임');
  });

  test('보낸 말은 곧바로 서고 기록에 닿으면 걷힌다', () {
    final c = Conversation();
    final echo = c.echo('  끝나면 커밋 ');
    expect(c.echoes, [echo]);
    expect(echo.sending, isTrue);
    final v = c.version;
    c.apply(
      lines([
        {
          'type': 'queue-operation',
          'operation': 'enqueue',
          'content': '끝나면 커밋',
          'timestamp': DateTime.now().toUtc().toIso8601String(),
        },
      ]),
      reset: false,
      next: 1,
    );
    expect(c.echoes, isEmpty);
    expect(c.version, greaterThan(v));

    final failed = c.echo('안 간 말');
    c.withdraw(failed);
    expect(c.echoes, isEmpty);
  });

  test('옛 기록의 같은 말은 새로 보낸 메아리를 걷지 않는다', () {
    final c = Conversation();
    c.echo('응');
    c.apply(lines([user('응')]), reset: true, next: 1);
    expect(c.echoes, hasLength(1));
  });

  test('이어진 도구는 한 묶음', () {
    final a = ChatTool('Read', 'a');
    final b = ChatTool('Grep', 'b');
    final rows = groupRows([ChatBubble(user: false, text: 'x'), a, b]);
    expect(rows.length, 2);
    expect((rows[1] as ToolRun).tools, [a, b]);
  });

  test('codex rollout: 말·도구·결과', () {
    final c = Conversation();
    Map<String, Object?> ev(String type, Map<String, Object?> payload) => {
      'timestamp': '2026-09-25T01:00:00Z',
      'type': type,
      'payload': payload,
    };
    c.apply(
      lines([
        ev('event_msg', {'type': 'user_message', 'message': '테스트 돌려'}),
        ev('event_msg', {'type': 'user_message', 'message': '테스트 돌려'}),
        ev('response_item', {
          'type': 'function_call',
          'name': 'shell',
          'call_id': 'c1',
          'arguments': jsonEncode({
            'command': ['bash', '-lc', 'flutter test'],
          }),
        }),
        ev('response_item', {
          'type': 'function_call_output',
          'call_id': 'c1',
          'output': jsonEncode({
            'output': 'failed',
            'metadata': {'exit_code': 1},
          }),
        }),
        ev('event_msg', {'type': 'agent_message', 'message': '하나 실패'}),
      ]),
      reset: true,
      next: 1,
    );
    expect(c.items.length, 3);
    final tool = c.items[1] as ChatTool;
    expect(tool.summary, 'flutter test');
    expect(tool.result, 'failed');
    expect(tool.error, isTrue);
    expect((c.items[2] as ChatBubble).mine, isFalse);
  });

  test('mod 가 넣은 말은 사람이 쓴 말만 보인다', () {
    const raw = "The kasaterm-bridge plugin sent a message:\nUse the Bash tool to run exactly: touch y1.txt\n\nThis is how Claude Code surfaces a prompt a plugin submits between turns — it starts this turn in the user's place. Address the message above.";
    expect(stripMeta(raw), 'Use the Bash tool to run exactly: touch y1.txt');
    expect(stripMeta('The plan plugin sent a message: is a sentence'), 'is a sentence');
    expect(stripMeta('The big plan plugin sent a message: x'), 'The big plan plugin sent a message: x');
  });

  test('tell·완료 보고는 보낸 쪽 이름을 단다', () {
    String? who(String raw) {
      final m = relayedMessage(stripMeta(raw));
      return m == null ? null : '${m.name}|${m.via}|${m.body}';
    }

    expect(who('⟦나래⟧ 폰 판 구워서 올려'), '나래|쪽지|폰 판 구워서 올려');
    expect(
      who('\n\n<pasted_content id="95ad">\n⟦하스⟧ 나쵸 쪽 답\n둘째 줄\n</pasted_content id="95ad">\n'),
      '하스|쪽지|나쵸 쪽 답\n둘째 줄',
    );
    expect(who('[완료] 시라유키(%0) — 카사넷 끝'), '시라유키|완료 보고|카사넷 끝');
    expect(who('[완료] 표시만 친 사람 말'), isNull);
    expect(who('사람 말'), isNull);
  });

  test('이름 없이 맡긴 일은 선생님 말풍선이 아니다', () {
    String? who(String raw) {
      final m = relayedMessage(stripMeta(raw));
      return m == null ? null : '${m.name}|${m.via}|${m.body}';
    }

    const hint = "끝나면 `kasaterm-cli done succeeded '끝난 것·남은 것'`(못 끝냈으면 failed)으로 한 번 보고해 주세요.";
    const start = 'Kasaterm: read `kasaterm-cli guide TOPIC` once when needed: collab.';
    expect(who('폰 알림 고쳐\n\n둘째 문단\n\n$start\n\n$hint'), '카사텀|맡긴 일|폰 알림 고쳐\n\n둘째 문단');
    expect(who('폰 알림 고쳐\n\n$hint'), '카사텀|맡긴 일|폰 알림 고쳐');
    expect(who('⟦쿠모⟧ 일\n\n$hint'), startsWith('쿠모|쪽지|'));
    expect(who('$hint\n\n사람 말'), isNull);
    expect(who(hint), isNull);
  });

  test('화면의 선택 메뉴 — ❯ 커서가 있어야 메뉴', () {
    final permission = parsePromptMenu([
      ' Bash command',
      '   cargo test',
      ' Do you want to proceed?',
      ' ❯ 1. Yes',
      '   2. Yes, and don\'t ask again for cargo test commands',
      '   3. No, and tell Claude what to do differently (esc)',
    ]);
    expect(permission, isNotNull);
    expect(permission!.title, 'Do you want to proceed?');
    expect(permission.options.map((o) => o.index), [1, 2, 3]);
    expect(permission.cursor, 0);

    final question = parsePromptMenu([
      '☐ 위치',
      '어디에 둘까?',
      '',
      '  1. 위',
      '     앱바 밑',
      '❯ 2. 아래',
      '     입력줄 위',
      '  3. Type something.',
    ]);
    expect(question?.cursor, 1);
    expect(question?.options.length, 3);

    expect(parsePromptMenu(['할 일:', '1. 빌드', '2. 테스트', '3. 커밋']), isNull);
  });

  // Claude Code 2.1.291·codex 0.160.1 의 실제 창(100칸) — 데스크톱 parse.rs 의 같은 이름 시험과 같은 줄.
  test('실제 승인 창 — 도구·입력 원문과 선택지 문구를 그대로', () {
    final rule = '─' * 100;
    final dash = '╌' * 100;
    final bash = parsePromptMenu([
      '⏺ Removing nothing-here.txt file with force flag',
      rule,
      ' Bash command',
      '',
      '   rm -f nothing-here.txt',
      '   Remove nothing-here.txt file with force flag',
      '',
      dash,
      ' Do you want to proceed?',
      ' ❯ 1. Yes',
      '   2. Yes, and always allow access to /private/tmp/kasa_nagi/tui/work from this project',
      '   3. No',
      '',
      ' Esc to cancel · Tab to amend',
    ])!;
    expect(bash.title, 'Do you want to proceed?');
    expect(bash.context, ['Bash command', 'rm -f nothing-here.txt', 'Remove nothing-here.txt file with force flag']);
    expect(bash.options.map((o) => o.label), [
      'Yes',
      'Yes, and always allow access to /private/tmp/kasa_nagi/tui/work from this project',
      'No',
    ]);
    expect(bash.options.every((o) => o.note.isEmpty), isTrue);

    final write = parsePromptMenu([
      rule,
      ' Create file',
      ' note.txt',
      dash,
      '  1 hi',
      dash,
      ' Do you want to create note.txt?',
      ' ❯ 1. Yes',
      '   2. Yes, and switch to accept edits (auto-approve file edits and common file commands) for this',
      '      session (shift+tab)',
      '   3. No',
    ])!;
    expect(write.options[1].label,
        'Yes, and switch to accept edits (auto-approve file edits and common file commands) for this session (shift+tab)');
    expect(write.context, ['Create file', 'note.txt', '1 hi']);

    final question = parsePromptMenu([
      rule,
      ' ☐ 색상 선택',
      '',
      '어떤 색을 선호하나요?',
      '',
      '❯ 1. 빨강',
      '     밝고 활기찬 빨간색',
      '  2. 파랑',
      '     침착하고 안정적인 파란색',
      '  3. Type something.',
      rule,
      '  4. Chat about this',
      '',
      'Enter to select · ↑/↓ to navigate · Esc to cancel',
    ])!;
    expect(question.title, '어떤 색을 선호하나요?');
    expect(question.context, ['☐ 색상 선택']);
    expect(question.options.length, 4);
    expect(question.options[0].note, '밝고 활기찬 빨간색');
    expect(question.options[2].note, '');

    final codex = parsePromptMenu([
      '• Running touch hello.txt',
      '',
      '  Would you like to run the following command?',
      '',
      '  Environment: local',
      '',
      '  Reason: Allow me to create hello.txt in the current workspace?',
      '',
      '  \$ touch hello.txt',
      '',
      '› 1. Yes, proceed (y)',
      "  2. Yes, and don't ask again for commands that start with `touch hello.txt` (p)",
      '  3. No, and tell Codex what to do differently (esc)',
      '',
      '  Press enter to confirm or esc to cancel',
    ])!;
    expect(codex.title, '\$ touch hello.txt');
    expect(codex.context, [
      'Would you like to run the following command?',
      'Environment: local',
      'Reason: Allow me to create hello.txt in the current workspace?',
    ]);
    expect(codex.options[2].label, 'No, and tell Codex what to do differently (esc)');
  });

  test('미리보기 붙은 질문 — 선택지가 상자 높이만큼 위에 서도 메뉴, 상자 글은 안 섞인다', () {
    final menu = parsePromptMenu(previewQuestionScreen)!;
    expect(menu.title, '나쵸 앱에서 세션을 어떻게 보여줄까?');
    expect(menu.context, ['☐ 폰 모양']);
    expect([for (final o in menu.options) o.label], ['세션 목록 → 누르면 그 대화 (추천)', '대화 안에 세션별 탭']);
    expect([for (final o in menu.options) o.note], ['', '']);
    expect(menu.cursor, 0);

    // 고른 뒤 입력창으로 돌아온 화면 — 지난 질문은 이제 메뉴가 아니다.
    expect(
      parsePromptMenu([
        ...previewQuestionScreen.take(previewQuestionScreen.indexOf('  Chat about this') - 1),
        '',
        '⏺ User answered: 세션 목록 → 누르면 그 대화 (추천)',
        '─' * 40,
        '❯ ',
        '─' * 40,
      ]),
      isNull,
    );
  });

  test('같은 칸 번호의 다른 파일 — sessionId 없는 codex 줄 뒤에도 옛 대화에 잇지 않는다', () {
    final c = Conversation();
    final codex = lines([
      {
        'timestamp': '2026-10-12T13:42:00Z',
        'type': 'event_msg',
        'payload': {'type': 'user_message', 'message': '지금 폴더 이름만 한 줄로 알려줘'},
      },
    ]);
    expect(c.apply(codex, reset: true, next: 900, source: 'rollout-2026-10-12-01a1.jsonl'), isTrue);
    expect(c.items, isNotEmpty);
    // 새 칸의 claude 기록이 옛 자리보다 길게 자라 서버가 이어 받기로 답했다(옛 서버) — 출처가 다르면 거절.
    final fresh = lines([user('새 칸의 첫 말')]);
    expect(c.apply(fresh, reset: false, next: 1400, source: '16957aca.jsonl'), isFalse);
    // 출처를 모르는 옛 서버의 답은 예전처럼 받는다.
    final old = Conversation()..apply(codex, reset: true, next: 900);
    expect(old.apply(fresh, reset: false, next: 1400), isTrue);
    expect(old.source, '');
    c.clear();
    expect((c.offset, c.source), (0, ''));
    expect(c.apply(fresh, reset: true, next: 120, source: '16957aca.jsonl'), isTrue);
    expect(c.source, '16957aca.jsonl');
  });
}
