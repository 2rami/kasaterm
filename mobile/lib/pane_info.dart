/// 칸 정보의 사실 — 원본 앱이 `/term/pane-info` 로 짓는다(거울 기기가 받는 것과 같은 답).
library;

const paneInfoSchema = 'kasa.pane-info.v1';

String _s(Map j, String k) => j[k] is String ? j[k] as String : '';
int _i(Map j, String k) => j[k] is num ? (j[k] as num).toInt() : 0;
List<Map> _list(Map j, String k) => [for (final v in (j[k] is List ? j[k] as List : const [])) if (v is Map) v];

class FocusTool {
  const FocusTool({required this.tool, this.label = '', this.agent = false, this.ageMs = 0, this.tookMs, this.error = false});
  factory FocusTool.fromJson(Map j) => FocusTool(
        tool: _s(j, 'tool'),
        label: _s(j, 'label'),
        agent: j['agent'] == true,
        ageMs: _i(j, 'age_ms'),
        tookMs: j['took_ms'] is num ? (j['took_ms'] as num).toInt() : null,
        error: j['error'] == true,
      );
  final String tool;
  final String label;
  final bool agent;
  final int ageMs;
  final int? tookMs;
  final bool error;
}

class FocusTask {
  const FocusTask({required this.kind, this.label = '', this.status = '', this.ageMs = 0});
  factory FocusTask.fromJson(Map j) =>
      FocusTask(kind: _s(j, 'kind'), label: _s(j, 'label'), status: _s(j, 'status'), ageMs: _i(j, 'age_ms'));
  final String kind;
  final String label;
  final String status;
  final int ageMs;
}

class FocusFacts {
  const FocusFacts({
    this.state = '',
    this.tools = const [],
    this.recent = const [],
    this.background = const [],
    this.contextTokens,
    this.contextWindow,
    this.contextPercent,
    this.askTool,
    this.askPreview = '',
    this.askAgeMs = 0,
  });
  factory FocusFacts.fromJson(Map j) {
    final c = j['context'] is Map ? j['context'] as Map : null;
    final a = j['ask'] is Map ? j['ask'] as Map : null;
    int? n(Object? v) => v is num ? v.toInt() : null;
    return FocusFacts(
      state: _s(j, 'state'),
      tools: [for (final t in _list(j, 'tools')) FocusTool.fromJson(t)],
      recent: [for (final t in _list(j, 'recent')) FocusTool.fromJson(t)],
      background: [for (final t in _list(j, 'background')) FocusTask.fromJson(t)],
      contextTokens: n(c?['tokens']),
      contextWindow: n(c?['window']),
      contextPercent: c?['percent'] is num ? (c!['percent'] as num).toDouble() : null,
      askTool: a == null ? null : _s(a, 'tool'),
      askPreview: a == null ? '' : _s(a, 'preview'),
      askAgeMs: a == null ? 0 : _i(a, 'age_ms'),
    );
  }

  /// `working`·`resting`·`permission`·`question`·`compacting`.
  final String state;
  final List<FocusTool> tools;

  /// 끝난 도구, 최근 것부터.
  final List<FocusTool> recent;
  final List<FocusTask> background;
  final int? contextTokens;
  final int? contextWindow;
  final double? contextPercent;

  /// 승인 요청이 없으면 null.
  final String? askTool;
  final String askPreview;
  final int askAgeMs;
}

class FocusPort {
  const FocusPort({required this.port, this.name = '', this.site = ''});
  final int port;

  /// 그 포트를 쥔 프로세스 이름.
  final String name;

  /// 표준 서비스 이름이나 그 서버가 응답한 `<title>`.
  final String site;
}

class FocusCard {
  const FocusCard({
    required this.pane,
    this.harness = '',
    this.shell = '',
    this.program = '',
    this.cwd = '',
    this.model = '',
    this.effort = '',
    this.facts,
    this.ports = const [],
  });
  factory FocusCard.fromJson(Map j) => FocusCard(
        pane: _s(j, 'pane'),
        harness: _s(j, 'harness'),
        shell: _s(j, 'shell'),
        program: _s(j, 'program'),
        cwd: _s(j, 'cwd'),
        model: _s(j, 'model'),
        effort: _s(j, 'effort'),
        facts: j['facts'] is Map ? FocusFacts.fromJson(j['facts'] as Map) : null,
        ports: [
          for (final p in _list(j, 'ports'))
            if (p['port'] is num) FocusPort(port: (p['port'] as num).toInt(), name: _s(p, 'name'), site: _s(p, 'site')),
        ],
      );

  final String pane;

  /// `claude`·`codex`·`agy` — 셸뿐이면 빈 값.
  final String harness;
  final String shell;

  /// 에이전트가 아닌 칸에서 셸 위에 지금 도는 프로그램.
  final String program;
  final String cwd;
  final String model;
  final String effort;

  /// 연결 mod 가 알린 지금(claude 칸만).
  final FocusFacts? facts;
  final List<FocusPort> ports;
}

/// `/term/pane-info` 한 번의 답. 신원이 안 맞거나 옛 데스크톱이면 [error].
class PaneInfoAnswer {
  const PaneInfoAnswer({this.card, this.seq, this.error});
  factory PaneInfoAnswer.fromJson(Object? body) {
    if (body is! Map || body['schema'] != paneInfoSchema) return const PaneInfoAnswer(error: 'update_needed');
    if (body['ok'] != true) return PaneInfoAnswer(error: _s(body, 'error').isEmpty ? 'unknown' : _s(body, 'error'));
    final card = body['card'];
    return PaneInfoAnswer(card: card is Map ? FocusCard.fromJson(card) : null, seq: _s(body, 'seq'));
  }
  final FocusCard? card;
  final String? seq;
  final String? error;
}

/// 못 읽은 까닭을 사람 말로 — 데스크톱 거울 카드(`info_focus.rs remote_answer`)와 같은 말. 폰에겐 원본이 데스크톱이다.
String paneInfoIssue(String code) => switch (code) {
      'update_needed' => '데스크톱 앱이 이전 버전이라 이 칸의 정보를 못 받아요',
      'source_changed' || 'pane_gone' => '칸이 바뀌었어요 — 다시 읽는 중이에요',
      'unreachable' => '데스크톱에 닿지 않아요 — 다시 잇는 중이에요',
      _ => '데스크톱이 이 칸의 정보를 못 내줬어요',
    };

/// 누르는 줄 — 경로(폰은 그 기기 폴더를 못 여니 경로를 복사)·포트(개발 서버 화면으로 연다).
class FocusLink {
  const FocusLink(this.name, this.value, {this.path, this.port});
  final String name;
  final String value;
  final String? path;
  final int? port;
}

String focusSeconds(int s) {
  if (s < 60) return '$s초';
  if (s < 3600) return '${s ~/ 60}분';
  final h = s ~/ 3600, m = (s % 3600) ~/ 60;
  return m == 0 ? '$h시간' : '$h시간 $m분';
}
