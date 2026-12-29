import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/conversation.dart';
import 'package:kasaterm_mobile/my_prompts.dart';
import 'package:kasaterm_mobile/pane_info.dart';

void main() {
  group('칸 정보의 답', () {
    test('사실은 그대로 실리고, 모르는 것은 비어 있다', () {
      final answer = PaneInfoAnswer.fromJson(jsonDecode(jsonEncode({
        'schema': 'kasa.pane-info.v1',
        'ok': true,
        'seq': '4.ab',
        'card': {
          'pane': '%14',
          'harness': 'claude',
          'cwd': '/Users/someone/work/repo',
          'facts': {
            'state': 'permission',
            'tools': [
              {'tool': 'Bash', 'label': 'npm test', 'age_ms': 12000},
            ],
            'recent': [
              {'tool': 'Edit', 'label': 'a.rs', 'took_ms': 200, 'error': true},
            ],
            'background': [
              {'kind': 'shell', 'label': 'npm run dev', 'status': 'running', 'age_ms': 180000},
            ],
            'context': {'tokens': 124000, 'window': 200000, 'percent': 62.0},
            'ask': {'tool': 'Bash', 'preview': 'rm -rf build', 'age_ms': 3000},
          },
          'ports': [
            {'port': 5173, 'name': 'node', 'site': 'Vite App'},
          ],
        },
      })));
      final facts = answer.card!.facts!;
      expect((answer.seq, facts.contextPercent, facts.contextTokens, facts.contextWindow), ('4.ab', 62.0, 124000, 200000));
      expect((facts.tools.single.label, facts.recent.single.error, facts.background.single.ageMs), ('npm test', true, 180000));
      expect((facts.askTool, facts.askPreview, answer.card!.ports.single.site), ('Bash', 'rm -rf build', 'Vite App'));
      expect(answer.card!.model, isEmpty);
    });

    test('못 받은 답은 까닭으로 — 이전 버전 데스크톱·신원 바뀜', () {
      expect(PaneInfoAnswer.fromJson({'schema': 'kasa.pane-info.v1', 'ok': false, 'error': 'source_changed'}).error, 'source_changed');
      expect(PaneInfoAnswer.fromJson({'ok': true}).error, 'update_needed');
      expect(paneInfoIssue('update_needed'), contains('이전 버전'));
    });
  });

  group('「내 프롬프트」 — 데스크톱 info_prompts.rs 와 같은 규칙', () {
    String line(Map<String, Object?> ev) => jsonEncode(ev);
    Map<String, Object?> user(String text, String at) =>
        {'type': 'user', 'timestamp': at, 'message': {'role': 'user', 'content': text}};

    test('친 말과 고른 답만, 새 것이 위 — 쪽지·슬래시 명령은 빼고 답은 고른 때', () {
      final c = Conversation();
      final raw = [
        user('첫 질문\n둘째 줄', '2026-11-13T01:00:00Z'),
        {
          'type': 'assistant',
          'timestamp': '2026-11-13T01:00:05Z',
          'message': {
            'content': [
              {
                'type': 'tool_use',
                'id': 'q1',
                'name': 'AskUserQuestion',
                'input': {
                  'questions': [
                    {'question': '어떤 색?', 'header': '색', 'options': []},
                  ],
                },
              },
            ],
          },
        },
        {
          'type': 'user',
          'timestamp': '2026-11-13T03:30:00Z',
          'message': {
            'content': [
              {'type': 'tool_result', 'tool_use_id': 'q1', 'content': 'User has answered your questions: "어떤 색?"="파랑". You can now continue.'},
            ],
          },
        },
        user('⟦쿠모⟧ 쪽지 왔어요', '2026-11-13T04:00:00Z'),
        user('<command-name>/model</command-name>', '2026-11-13T04:10:00Z'),
        user('  ❯  둘째   질문 ', '2026-11-13T05:00:00Z'),
      ].map(line).join('\n');
      c.apply('$raw\n', reset: true, next: raw.length + 1);
      final prompts = myPrompts(groupRows(c.items));
      expect([for (final p in prompts) (p.text, p.asked)], [
        ('❯  둘째   질문', null),
        ('파랑', '어떤 색?'),
        ('첫 질문\n둘째 줄', null),
      ]);
      expect(prompts[1].at!.isAtSameMomentAs(DateTime.utc(2026, 11, 13, 3, 30)), isTrue, reason: '답은 물은 때가 아니라 고른 때');
      expect(prompts[1].row, isA<ChatAnswered>());
      // 체크 열쇠는 데스크톱 check_key 꼴 — 친 초|머리글(마커·공백 걷은 앞 40자)|질문 머리글.
      final at = DateTime.utc(2026, 11, 13, 5).millisecondsSinceEpoch ~/ 1000;
      expect(prompts[0].checkKey, '$at|둘째질문|');
      expect(prompts[1].checkKey.endsWith('|파랑|어떤색?'), isTrue);
    });

    test('머리글은 앞 40자, codex 의 질문 답도 답으로', () {
      expect(headKey('${'가' * 50}\n다음'), '가' * 40);
      expect(headKey('> 하나 둘'), '하나둘');
      const reply = '<send_user_message_question_reply>[{"question":"배포?","answer":"프리뷰"}]</send_user_message_question_reply>';
      final codex = Conversation()
        ..apply(jsonEncode({'type': 'event_msg', 'payload': {'type': 'user_message', 'message': reply}}), reset: true, next: 1);
      expect([for (final p in myPrompts(codex.items)) (p.text, p.asked)], [('프리뷰', '배포?')]);
      expect(myPrompts([ChatBubble(user: true, text: '보내는 중', sending: true)]), isEmpty);
      expect(myPrompts([ChatBubble(user: true, text: '예약', queued: true)]), isEmpty);
    });

    test('친 시각은 월.일 시:분, 해가 다르면 앞에 해', () {
      final now = DateTime(2026, 11, 13, 12);
      expect(promptClock(DateTime(2026, 3, 5, 9, 7), now: now), '03.05 09:07');
      expect(promptClock(DateTime(2025, 10, 12, 22, 46), now: now), '2025.10.12 22:46');
    });
  });
}
