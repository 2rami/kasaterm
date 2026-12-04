/// 셸 칸의 「명령 + 결과」 묶음 — 데스크톱 `/term/blocks` 답을 쌓는 순수 Dart 모델.
/// PC 거울(`app/kasaterm/src/shell_view.rs`)과 같은 합치기 규칙이다. 정본은
/// `docs/mirror-render.md`.
library;

import 'grid.dart';

/// 와이어 색 수 → 격자와 같은 색. 0~255 는 팔레트 번호, `0x1000000 | rgb` 는 트루컬러.
CellColor wireColor(Object? v) {
  if (v is! int) return const DefaultColor();
  if (v < 256) return IndexColor(v);
  return RgbColor((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff);
}

List<Run> _line(Object? raw) => raw is List
    ? [
        for (final s in raw)
          if (s is Map)
            Run(
              s['t'] is String ? s['t'] as String : '',
              wireColor(s['f']),
              wireColor(s['b']),
              (s['s'] as num?)?.toInt() ?? 0,
            ),
      ]
    : const [];

/// 결과 속 폴더 고리 — [line] 번째 줄의 [start]부터 [length] 글자가 [path] 폴더다.
/// 원본 기계가 실제로 있는 폴더만 준다(`kasa-git shell_blocks.rs dir_links`).
class ShellLink {
  const ShellLink(this.line, this.start, this.length, this.path);
  final int line;
  final int start;
  final int length;
  final String path;
}

/// 홈 폴더를 `~` 로 줄인다 — 원본 기계의 홈은 몰라도 macOS·리눅스 꼴이면 알아본다.
String tildePath(String path) =>
    path.replaceFirstMapped(RegExp(r'^/(Users|home)/[^/]+(?=/|$)'), (_) => '~');

/// 셸에 그대로 칠 수 있게 작은따옴표로 감싼다.
String shellQuote(String path) => "'${path.replaceAll("'", r"'\''")}'";

class ShellBlock {
  ShellBlock({
    required this.id,
    required this.cmd,
    required this.startMs,
    required this.running,
    required this.lines,
    this.exit,
    this.ms,
    this.tui = false,
    this.dropped = 0,
    this.gapAt,
    this.gap = 0,
    this.links = const [],
  });

  final int id;
  final String cmd;
  final int? exit;
  final int? ms;
  final int startMs;
  final bool running;

  /// 전체 화면 프로그램(vim 등)이었다 — 그 화면은 원본 칸에만 있다.
  final bool tui;

  /// 너무 길어 원본이 앞에서 버린 줄 수.
  final int dropped;

  /// 가운데가 빠졌을 수 있다 — [gapAt] 자리에 [gap] 줄.
  final List<List<Run>> lines;
  final int? gapAt;
  final int gap;
  final List<ShellLink> links;

  static ShellBlock? parse(Object? raw) {
    if (raw is! Map || raw['id'] is! int) return null;
    int? n(String k) => (raw[k] as num?)?.toInt();
    return ShellBlock(
      id: raw['id'] as int,
      cmd: raw['cmd'] is String ? raw['cmd'] as String : '',
      exit: n('exit'),
      ms: n('ms'),
      startMs: n('start_ms') ?? 0,
      running: raw['running'] == true,
      tui: raw['tui'] == true,
      dropped: n('dropped') ?? 0,
      lines: raw['lines'] is List
          ? [for (final l in raw['lines'] as List) _line(l)]
          : const [],
      gapAt: n('gap_at'),
      gap: n('gap') ?? 0,
      links: [
        if (raw['links'] is List)
          for (final l in raw['links'] as List)
            if (l is List &&
                l.length >= 4 &&
                l[0] is int &&
                l[1] is int &&
                l[2] is int &&
                l[3] is String)
              ShellLink(l[0] as int, l[1] as int, l[2] as int, l[3] as String),
      ],
    );
  }

  /// 결과 줄을 평문으로 — 복사용.
  String get plain => lines.map((l) => l.map((r) => r.text).join()).join('\n');
}

class ShellFeed {
  int? since;
  bool loaded = false;
  bool integration = false;
  bool alt = false;
  final List<ShellBlock> blocks = [];

  /// 셸이 마지막으로 알린 폴더와 그 저장소 브랜치 — 입력칸 위 맥락 줄(워프의 폴더·브랜치).
  String? cwd;
  String? branch;

  /// 바뀔 때마다 오른다 — 화면이 이것만 보고 다시 그린다.
  int version = 0;

  bool get running => blocks.any((b) => b.running);

  /// 친 명령이 없는 셸 — `cd` 만 쳤어도 그렇다. 트리에서 폴더를 눌러 옮겨 다니는 동안 트리가 안 사라지게
  /// (PC `shell_view/tree.rs fresh` 와 같다).
  bool get fresh => blocks.every((b) {
    final cmd = b.cmd.trim();
    return !b.running && (cmd == 'cd' || cmd.startsWith('cd ')) && b.exit == 0 && b.plain.trim().isEmpty;
  });

  /// 다 끝난 블록 중 가장 큰 id — 그 아래 끝난 블록은 다시 안 받는다.
  int get have => blocks
      .where((b) => !b.running)
      .fold(0, (m, b) => b.id > m ? b.id : m);

  /// 원본 답 하나를 합친다. 원본 셸이 새로 떠 번호가 처음부터 다시 매겨졌으면 버린다.
  void merge(Map<String, Object?> answer) {
    since = (answer['since'] as num?)?.toInt();
    integration = answer['integration'] == true;
    alt = answer['alt'] == true;
    cwd = answer['cwd'] is String ? answer['cwd'] as String : null;
    branch = answer['branch'] is String ? answer['branch'] as String : null;
    final oldest = (answer['oldest'] as num?)?.toInt() ?? 0;
    final incoming = ((answer['blocks'] as List?) ?? const [])
        .map(ShellBlock.parse)
        .whereType<ShellBlock>()
        .toList();
    // 원본이 가진 가장 새 번호가 보는 쪽 것보다 작으면 원본 셸이 새로 떠 번호가 처음부터다.
    final newest = (answer['newest'] as num?)?.toInt() ?? 0;
    if (newest < have) blocks.clear();
    blocks.removeWhere((b) => b.id < oldest);
    for (final b in incoming) {
      final at = blocks.indexWhere((x) => x.id == b.id);
      if (at >= 0) {
        blocks[at] = b;
      } else {
        blocks.add(b);
      }
    }
    blocks.sort((a, b) => a.id.compareTo(b.id));
    loaded = true;
    version++;
  }

  /// 펼치기로 통째 받은 블록을 갈아 끼운다.
  void replace(ShellBlock whole) {
    final at = blocks.indexWhere((b) => b.id == whole.id);
    if (at < 0) return;
    blocks[at] = whole;
    version++;
  }
}

/// 사람이 읽는 걸린 시간. 눈 깜짝할 새(10ms 미만)는 빈 글이다.
String tookLabel(int ms) {
  if (ms < 10) return '';
  if (ms < 1000) return '${(ms / 1000).toStringAsFixed(2)}초';
  if (ms < 10000) return '${(ms / 1000).toStringAsFixed(1)}초';
  final s = ms ~/ 1000;
  if (s < 60) return '$s초';
  if (s < 3600) return '${s ~/ 60}분 ${s % 60}초';
  return '${s ~/ 3600}시간 ${s % 3600 ~/ 60}분';
}

/// 빈 셸 트리의 한 줄 — 원본 기기 `/term/tree?git=1` 목록 한 칸. [git] 은 M·A·D·R·U·?·• 중 하나.
class TreeEntry {
  const TreeEntry(this.name, {this.dir = false, this.repo = false, this.git, this.ignored = false});

  final String name;
  final bool dir;
  final bool repo;
  final String? git;
  final bool ignored;

  static List<TreeEntry> parseAll(Object? entries) => [
    if (entries is List)
      for (final e in entries)
        if (e is Map && e['name'] is String)
          TreeEntry(
            e['name'] as String,
            dir: e['is_dir'] == true,
            repo: e['is_repo'] == true,
            git: e['git'] is String && (e['git'] as String).isNotEmpty ? e['git'] as String : null,
            ignored: e['ignored'] == true,
          ),
  ];
}

/// 윗 폴더. 뿌리(`/`)면 null.
String? parentDir(String dir) {
  final trimmed = dir.endsWith('/') && dir.length > 1 ? dir.substring(0, dir.length - 1) : dir;
  final cut = trimmed.lastIndexOf('/');
  if (trimmed == '/' || cut < 0) return null;
  return cut == 0 ? '/' : trimmed.substring(0, cut);
}

String joinDir(String dir, String name) => dir.endsWith('/') ? '$dir$name' : '$dir/$name';

/// 입력칸 글 끝에 이어 붙일 후보 하나 — [text] 는 고른 뒤 입력칸 글 전체다.
class ShellCompletion {
  const ShellCompletion(this.label, this.text, {this.history = false});
  final String label;
  final String text;

  /// 지난 명령 통째 — 길게 누르면 바로 친다. 이름 후보는 이어 칠 게 남아 그러지 않는다.
  final bool history;
}

/// 이름 후보를 찾을 폴더 — [lead] 는 낱말에서 폴더까지 친 그대로(`src/`), [prefix] 는 그 뒤 이름 앞부분.
typedef CompletionTarget = ({String dir, String lead, String prefix});

/// 끝 낱말이 시작하는 자리 — `\ ` 는 이름 속 칸이라 가르지 않는다.
int lastWordStart(String text) {
  var at = text.length;
  while (at > 0 && !(text[at - 1] == ' ' && (at < 2 || text[at - 2] != r'\'))) {
    at--;
  }
  return at;
}

String _unescape(String word) => word.replaceAllMapped(RegExp(r'\\(.)'), (m) => m[1]!);

/// zsh 탭 완성과 같은 꼴로 — 셸이 가르는 글자 앞에 `\`.
String shellEscape(String name) =>
    name.replaceAllMapped(RegExp(r'''[\s'"\\$`!&;|<>()*?#\[\]{}]'''), (m) => '\\${m[0]}');

/// 끝 낱말이 가리키는 폴더. 첫 낱말은 명령이라 `/` 가 들어 있을 때만 이름을 찾는다. 따옴표·변수가 든 낱말과,
/// [home] 을 모르는 `~/` 는 셸만 풀 수 있어 null.
CompletionTarget? completionTarget(String text, {required String cwd, String? home}) {
  final start = lastWordStart(text);
  final word = text.substring(start);
  if (start == 0 && !word.contains('/')) return null;
  if (word.contains(RegExp(r'''['"$`]'''))) return null;
  final cut = word.lastIndexOf('/');
  final lead = word.substring(0, cut + 1);
  final plain = _unescape(lead);
  final String base;
  if (plain.startsWith('/')) {
    base = plain;
  } else if (plain.startsWith('~/')) {
    if (home == null) return null;
    base = joinDir(home, plain.substring(2));
  } else if (word.startsWith('~')) {
    return null;
  } else {
    base = plain.isEmpty ? cwd : joinDir(cwd, plain);
  }
  final dir = base.length > 1 && base.endsWith('/') ? base.substring(0, base.length - 1) : base;
  return (dir: dir, lead: lead, prefix: _unescape(word.substring(cut + 1)));
}

/// 친 글에 이어질 후보 — 앞부분이 같은 지난 명령(최근 것 먼저) 다음에 끝 낱말 자리의 이름. 이름은 대소문자를
/// 가리지 않고 맞추되 친 그대로 맞는 것이 먼저, `.` 으로 시작하는 이름은 `.` 을 쳤을 때만, `cd` 뒤엔 폴더만.
List<ShellCompletion> shellCompletions(
  String text, {
  required List<String> history,
  CompletionTarget? target,
  List<TreeEntry> entries = const [],
}) {
  if (text.trim().isEmpty) return const [];
  final out = <ShellCompletion>[];
  for (final cmd in history) {
    if (cmd.length > text.length && cmd.startsWith(text) && !out.any((c) => c.text == cmd)) {
      out.add(ShellCompletion(cmd, cmd, history: true));
      if (out.length == 4) break;
    }
  }
  if (target == null) return out;
  final head = text.substring(0, lastWordStart(text));
  final dirsOnly = RegExp(r'^\s*(cd|pushd)\s').hasMatch(text);
  final want = target.prefix.toLowerCase();
  final names = entries.where((e) =>
      (!e.name.startsWith('.') || target.prefix.startsWith('.')) &&
      (e.dir || !dirsOnly) &&
      e.name.toLowerCase().startsWith(want) &&
      (e.dir || e.name != target.prefix)).toList();
  final exact = names.where((e) => e.name.startsWith(target.prefix));
  for (final e in [...exact, ...names.where((e) => !e.name.startsWith(target.prefix))].take(24)) {
    final tail = e.dir ? '/' : ' ';
    out.add(ShellCompletion('${e.name}${e.dir ? '/' : ''}', '$head${target.lead}${shellEscape(e.name)}$tail'));
  }
  return out;
}
