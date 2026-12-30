import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart';

import 'conversation.dart';
import 'last_screen_disk.dart';
import 'server.dart';

/// 대화 하나를 마지막으로 본 자리. 대화 전체는 폰에 두지 않는다 — 원본 기기가 쥐고 있고, 위로 올리면 거기서 받는다.
class LastScreen {
  const LastScreen({
    required this.surfaceKey,
    required this.name,
    required this.title,
    required this.harness,
    required this.cwd,
    required this.source,
    required this.offset,
    required this.seenAt,
    this.pieces = const [],
  });

  final String surfaceKey;
  final String name;
  final String title;
  final String harness;
  final String cwd;

  /// 조각이 나온 기록 파일과 그 끝 자리.
  final String source;
  final int offset;
  final DateTime seenAt;

  /// 목록에서 읽은 것은 비어 있다.
  final List<ConversationPiece> pieces;

  String get displayTitle => title.trim().isNotEmpty ? title.trim() : name.trim().isNotEmpty ? name.trim() : '이름 없는 대화';

  String encode() => '${jsonEncode({
    'surface_key': surfaceKey,
    'name': name,
    'title': title,
    'harness': harness,
    'cwd': cwd,
    'source': source,
    'offset': offset,
    'seen_at': seenAt.millisecondsSinceEpoch,
  })}\n${jsonEncode([for (final (raw, archived) in pieces) [raw, archived]])}\n';

  static LastScreen? decode(String text) {
    try {
      final cut = text.indexOf('\n');
      final head = jsonDecode(cut < 0 ? text : text.substring(0, cut)) as Map<String, dynamic>;
      final body = cut < 0 ? const [] : jsonDecode(text.substring(cut + 1)) as List;
      return LastScreen(
        surfaceKey: head['surface_key'] as String,
        name: head['name'] as String,
        title: head['title'] as String,
        harness: head['harness'] as String,
        cwd: head['cwd'] as String,
        source: head['source'] as String,
        offset: head['offset'] as int,
        seenAt: DateTime.fromMillisecondsSinceEpoch(head['seen_at'] as int, isUtc: true),
        pieces: [for (final p in body) ((p as List)[0] as String, p[1] as bool)],
      );
    } catch (_) {
      // 쓰다 만 파일·이전 꼴 — 없는 셈 친다. 다음에 열 때 새로 쓴다.
      return null;
    }
  }
}

/// 연결 하나의 마지막 화면들. 스스로 받는 것은 알림이 온 칸뿐이고, 나머지는 사람이 본 것을 남긴다.
class LastScreens {
  LastScreens(this.server, {LastScreenDisk? disk, DateTime Function() clock = DateTime.now})
    : _disk = disk ?? openLastScreenDisk(),
      _clock = clock;

  static final _instances = Expando<LastScreens>();
  static LastScreens of(Server server) => _instances[server] ??= LastScreens(server);

  @visibleForTesting
  static void bind(Server server, LastScreens screens) => _instances[server] = screens;

  /// 원본의 첫 답과 같은 크기다 — 그보다 길게 두어도 여는 순간 첫 답으로 바뀐다.
  static const maxChars = 512 * 1024;

  final Server server;
  final LastScreenDisk? _disk;
  final DateTime Function() _clock;
  final _fetching = <String>{};

  static String _hash(String value) => sha256.convert(utf8.encode(value)).toString();
  late final String _scope = _hash(server.resumeScope);

  Future<LastScreen?> open(Pane pane) async => pane.surfaceKey == null ? null : read(pane.surfaceKey!);

  Future<LastScreen?> read(String surfaceKey) async {
    final text = await _disk?.read(_scope, _hash(surfaceKey));
    final screen = text == null ? null : LastScreen.decode(text);
    return screen?.surfaceKey == surfaceKey ? screen : null;
  }

  Future<List<LastScreen>> list() async => [
    for (final head in await _disk?.heads(_scope) ?? const <String>[]) ?LastScreen.decode(head),
  ]..sort((a, b) => b.seenAt.compareTo(a.seenAt));

  Future<void> put(LastScreen screen) async => _disk?.write(_scope, _hash(screen.surfaceKey), screen.encode());

  /// [conversation] 의 끝을 [pane] 의 마지막 화면으로 남긴다. 조각은 부른 자리에서 떠 두어 그 뒤에 바뀌어도 된다.
  Future<void> keep(Pane pane, Conversation conversation) =>
      _keep(pane, conversation.tail(maxChars), conversation.offset, conversation.source);

  Future<void> _keep(Pane pane, List<ConversationPiece> pieces, int offset, String source) async {
    final key = pane.surfaceKey;
    if (key == null || pane.isShell || pieces.isEmpty) return;
    try {
      await put(LastScreen(
        surfaceKey: key,
        name: pane.name,
        title: pane.session?.isNotEmpty == true ? pane.session! : pane.mapTitle,
        harness: pane.harness ?? 'claude',
        cwd: pane.cwd,
        source: source,
        offset: offset,
        seenAt: _clock().toUtc(),
        pieces: pieces,
      ));
    } catch (_) {
      // 폰 저장 공간이 없어도 보고 있는 대화는 그대로다.
    }
  }

  /// 알림이 온 칸의 첫 화면을 지금 받아 둔다 — 눌러 들어가면 새 대화가 바로 보이게. iOS 가 알림으로 깨워 준 30초 안에
  /// 끝나게 [deadline] 을 둔다. 같은 칸이 겹치면 하나만.
  Future<bool> fetch(String paneId, {String? machine, Duration deadline = const Duration(seconds: 20)}) async {
    if (server.isClosed || !_fetching.add('$machine $paneId')) return false;
    try {
      return await () async {
        final pane = (await server.panes(machine: machine)).where((p) => p.id == paneId).firstOrNull;
        if (pane == null || pane.isShell || pane.surfaceKey == null) return false;
        final chunk = await server.transcriptRaw(pane.id, 0, machine: pane.machine);
        if (chunk == null || chunk.raw.isEmpty || server.isClosed) return false;
        await _keep(pane, [(chunk.raw, false)], chunk.offset, chunk.source);
        return true;
      }().timeout(deadline);
    } catch (_) {
      // 끊김·시간 초과 — 눌러 들어가면 대화 화면이 원본에서 바로 받는다.
      return false;
    } finally {
      _fetching.remove('$machine $paneId');
    }
  }
}
