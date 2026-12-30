import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

import 'device_shape.dart';
import 'direct_return.dart';
import 'grid.dart';
import 'network_watch.dart';
import 'server.dart';
import 'term_socket.dart';

enum TermState { connecting, connected, reconnecting, gone }

/// pane 하나와의 소켓 — 격자 프레임을 받아 [grid] 에 반영하고, 키 바이트를 보낸다.
///
/// 규약: binary 프레임이 키 입력, text 프레임이 제어 JSON 이다. 키를 text 로
/// 보내면 서버가 JSON 으로 읽고 조용히 버린다.
class TermSession extends ChangeNotifier {
  TermSession(
    this.server,
    this.pane, {
    this.ping = defaultPing,
    this.connectWait = const Duration(seconds: 10),
  }) {
    server.addCloseListener(_serverClosed);
    server.routeChanges?.addListener(_routeChanged);
    NetworkWatch.instance.addListener(networkChanged);
  }

  /// 반쯤 열린 소켓을 알아채는 박자 — 핑 뒤 이만큼 퐁이 없으면 끊긴 것으로 보고 다시 붙는다(최대 두 배 걸린다).
  static const defaultPing = Duration(seconds: 15);
  final Duration ping;
  final Duration connectWait;

  final Server server;
  final Pane pane;
  final Grid grid = Grid();
  final images = <String, ui.Image>{};
  final _imageRequests = <String, Object>{};

  void _clearImages() {
    for (final image in images.values) {
      image.dispose();
    }
    images.clear();
    _imageRequests.clear();
  }

  void _syncImages() {
    final ids = grid.images.map((image) => image.id).toSet();
    images.removeWhere((id, image) {
      if (ids.contains(id)) return false;
      image.dispose();
      return true;
    });
    _imageRequests.removeWhere((id, _) => !ids.contains(id));
    for (final id in ids) {
      if (_imageRequests.containsKey(id)) continue;
      final request = Object();
      _imageRequests[id] = request;
      unawaited(_loadImage(id, request, _generation));
    }
  }

  Future<void> _loadImage(String id, Object request, int generation) async {
    try {
      final bytes = await server.imageBytes(server.uri('term/grid-image',
          query: {'pane': pane.id, 'id': id}, machine: pane.machine));
      if (_disposed || generation != _generation || _imageRequests[id] != request) return;
      final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
      try {
        final descriptor = await ui.ImageDescriptor.encoded(buffer);
        try {
          final scale = math.min(1.0, 2048 / math.max(descriptor.width, descriptor.height));
          final codec = await descriptor.instantiateCodec(
            targetWidth: math.max(1, (descriptor.width * scale).round()),
            targetHeight: math.max(1, (descriptor.height * scale).round()),
          );
          try {
            final image = (await codec.getNextFrame()).image;
            if (_disposed || generation != _generation || _imageRequests[id] != request) {
              image.dispose();
              return;
            }
            images[id] = image;
            grid.version++;
            notifyListeners();
          } finally {
            codec.dispose();
          }
        } finally {
          descriptor.dispose();
        }
      } finally {
        buffer.dispose();
      }
    } catch (_) {
      // A placement may have left the source before its bytes arrived.
      // Leave it blank, rather than retrying on every dirty grid frame.
    }
  }

  /// 살아 있는 화면 위의 지난 줄(오래된 순). 붙을 때 한 번 받고(`history`), 그 뒤로
  /// 화면이 위로 밀릴 때마다 서버가 흘려 준다(`scrolled`). 위로 넘겨 읽는 데 쓴다.
  /// 대체 화면(Claude 전체 화면·vim)인 동안은 비운다 — 그 화면엔 지난 줄이 없고, 원본이 대체
  /// 화면을 줄일 때 밀려 올라간 윗줄이 `scrolled` 로 와서 전체 화면 위에 옛 머리말이 겹쳐 보였다
  /// (2026-10-05 「풀스크린으로 바뀌고 나오는 거」). 나오면 원본의 지난 줄을 다시 받는다.
  final List<List<Run>> history = [];
  int historyVersion = 0;
  static const historyMax = 3000;
  static const historyAsk = 400;

  TermState state = TermState.connecting;
  String? note;
  bool mirror = true;

  /// 데스크톱 색. 세션마다 한 번 받는다 — 기계마다 테마가 다를 수 있어 pane 의 기계로 묻는다.
  DesignTokens? tokens;

  WebSocketChannel? _channel;

  /// 지금 소켓이 카사넷 입구(직통)로 붙었나.
  bool _direct = false;
  StreamSubscription<Object?>? _sub;
  Timer? _retry;
  Timer? _opening;
  bool _gateway = false;
  late final _return = DirectReturn(
    open: () {
      final uri = _wsUri();
      if (!server.isDirect(uri.replace(scheme: 'http'))) return null;
      return connectTermSocket(uri, protocols: server.wsProtocolsFor(uri), ping: ping);
    },
    move: () {
      _gateway = false;
      connect();
    },
    wait: connectWait,
  );

  /// 폰 터미널 보기가 원본 격자를 쥘 크기. 터미널 보기가 떠 있는 동안 쥔다(docs/webterm-handoff.md
  /// 「원본 크기는 마지막에 쓴 쪽이 쥔다」) — 데스크톱 폭으로 그린 TUI 를 폰 폭으로 접으면 줄 끝까지 칠한 배경·오른쪽
  /// 정렬·자리 잡아 그린 줄이 조각났다(2026-12-11 Codex 화면). 폰 폭으로 그리게 하면 어느 TUI 든 접을 일이 없다.
  (int, int)? _viewSize;
  bool _holdView = false;

  /// 서버가 `viewport_latest` 를 안다 — 모르는 옛 호스트엔 크기를 안 보낸다.
  bool _canHold = false;

  /// 이 연결이 쥐겠다고 보낸 크기. 연결이 끊기면 서버가 놓아 준다.
  (int, int)? _held;

  /// 원본의 사람이나 더 늦게 쓴 뷰어가 가져갔다(`lost`). 폰에서 다시 치거나 굴리거나 누르거나, 터미널로 돌아오거나
  /// 앱이 앞으로 올 때까지는 도로 빼앗지 않는다 — 데스크톱에서 그 칸을 쓰는 동안 폰이 떠 있다는 것만으로 칸 크기가
  /// 오가지 않게. 망이 바뀌어 저절로 다시 붙는 것은 사람 손이 아니라 그대로 비켜 둔다.
  bool _yielded = false;
  Timer? _viewTimer;
  int _backoffSec = 1;
  bool _paused = false;
  bool _disposed = false;
  int _generation = 0;

  void _serverClosed() {
    pause();
    state = TermState.gone;
    note = '로그인 연결이 종료되었어요.';
    if (!_disposed) notifyListeners();
  }

  void connect() {
    _retry?.cancel();
    _retry = null;
    _closeChannel();
    if (_paused || _disposed || server.isClosed || state == TermState.gone) return;
    state = state == TermState.connecting ? TermState.connecting : TermState.reconnecting;
    note = null;
    final generation = _generation;
    if (tokens == null) {
      server.designTokens(machine: pane.machine).then((t) {
        if (t == null || _disposed || server.isClosed || generation != _generation) return;
        tokens = t;
        notifyListeners();
      });
    }
    final uri = _wsUri(gateway: _gateway);
    _direct = server.isDirect(uri.replace(scheme: 'http'));
    final ch = connectTermSocket(uri, protocols: server.wsProtocolsFor(uri), ping: ping);
    _channel = ch;
    // A TCP/WebSocket handshake alone cannot prove that the desktop behind the gateway is sending frames.
    _opening = Timer(connectWait, () {
      if (generation == _generation) _lost();
    });
    var opened = false;
    _sub = ch.stream.listen(
      (data) { if (generation == _generation) _onData(data); },
      onError: (Object _) { if (generation == _generation) _lost(refused: opened ? null : uri); },
      onDone: () { if (generation == _generation) _lost(refused: opened ? null : uri); },
      cancelOnError: true,
    );
    ch.ready.then<void>(
      (_) { opened = true; },
      onError: (Object _) { if (generation == _generation) _lost(refused: uri); },
    );
    notifyListeners();
  }

  // from=phone|tablet — 폰·아이패드에서 친 Enter 에 데스크톱이 「⟦폰⟧」·「⟦태블릿⟧」 꼬리표를 붙여 세션이 어디서 온 말인지 안다.
  Uri _wsUri({bool gateway = false}) => server.wsUri(
    'term/ws',
    query: {'pane': pane.id, 'grid': '1', 'from': originFrom(), 'inline_images': '1'},
    machine: pane.machine,
    gateway: gateway,
  );

  /// 직통이 섰거나 잃었다. 잃은 쪽은 입구가 소켓을 끊어 [_lost] 로 관문에 다시 붙는다 — 여기서는 관문에 붙어 있던
  /// 소켓을 직통으로 옮긴다. 붙은 채로 두면 화면이 끝까지 관문 왕복(100ms 대)으로 온다.
  void _routeChanged() {
    if (_channel == null || _paused || _disposed || state != TermState.connected) return;
    final now = server.isDirect(_wsUri().replace(scheme: 'http'));
    if (now == _direct) return;
    _gateway = false;
    connect();
  }

  /// 앱을 켠 채 망이 바뀌었다 — 붙어 있던 소켓은 옛 망의 것이라 살아 있는 척하다 핑에야 끊기고, 그동안 친 키가
  /// 사라진다. 관문으로 곧바로 다시 붙는다. 새 망에서 직통이 서면 [_routeChanged] 가 옮겨 준다.
  void networkChanged() {
    if (_paused || _disposed || server.isClosed || state == TermState.gone) return;
    _backoffSec = 1;
    _gateway = true;
    _return.reset();
    connect();
  }

  void _onData(Object? data) {
    if (data is! String) return;
    final Object? m;
    try {
      m = jsonDecode(data);
    } catch (_) {
      return;
    }
    if (m is! Map) return;
    final msg = m.cast<String, Object?>();
    switch (msg['t']) {
      case 'size':
        _opening?.cancel();
        _opening = null;
        grid.apply({'cols': msg['cols'], 'rows': msg['rows']});
        mirror = msg['mirror'] == true;
        state = TermState.connected;
        note = null;
        _backoffSec = 1;
        if (_gateway) _return.start();
        _sendJson({'t': 'history', 'rows': historyAsk});
        // 크기가 바뀔 때마다 오는 size 에는 capabilities 가 없다 — 첫 악수에서만 판정한다.
        final caps = msg['capabilities'];
        if (caps is Map) {
          _clearImages();
          _canHold = caps['viewport_latest'] != null;
          _held = null;
          _syncView();
        }
      case 'viewport':
        if (msg['lost'] == true) {
          _held = null;
          _yielded = true;
        } else if (msg['granted'] != true && _held != null) {
          _held = null;
        }
        return;
      case 'history':
        if (grid.alt) return;
        history
          ..clear()
          ..addAll(_rows(msg['rows']));
        historyVersion++;
      case 'scrolled':
        if (grid.alt) return;
        history.addAll(_rows(msg['rows']));
        if (history.length > historyMax) {
          history.removeRange(0, history.length - historyMax);
        }
        historyVersion++;
      case 'grid':
        _opening?.cancel();
        _opening = null;
        final wasAlt = grid.alt;
        grid.apply(msg);
        _syncImages();
        if (state != TermState.connected) state = TermState.connected;
        if (grid.alt && !wasAlt && history.isNotEmpty) {
          history.clear();
          historyVersion++;
        } else if (wasAlt && !grid.alt) {
          _sendJson({'t': 'history', 'rows': historyAsk});
        }
      case 'gone':
        // 세션이 진짜 끝났다 — 유실과 달리 다시 붙을 곳이 없다.
        state = TermState.gone;
        note = '이 캐릭터의 화면이 끝났다';
        _closeChannel();
      default:
        return;
    }
    notifyListeners();
  }

  /// [refused] 는 악수조차 못 마친 소켓의 주소다. 망 유실과 달리 관문이 거절한 것이면(계정에 없는 기계 등) 몇 번을
  /// 다시 붙어도 같으니, 「다시 연결 중」만 띄우지 않고 그 까닭을 [note] 로 보인다.
  void _lost({Uri? refused}) {
    if (_disposed || _paused || state == TermState.gone) return;
    if (_channel == null) return;
    final fallback = _direct && !_gateway;
    if (fallback) _gateway = true;
    _closeChannel();
    state = TermState.reconnecting;
    _retry = Timer(fallback ? Duration.zero : Duration(seconds: _backoffSec), connect);
    _backoffSec = math.min(_backoffSec * 2, 10);
    notifyListeners();
    if (refused != null && !fallback) _explain(refused);
  }

  Future<void> _explain(Uri refused) async {
    final generation = _generation;
    final why = await server.socketRefusal(refused);
    if (_disposed || generation != _generation || state != TermState.reconnecting || why == note) return;
    note = why;
    notifyListeners();
  }

  bool get canSend => (server.share?.touch ?? true) && !server.isClosed && state == TermState.connected && _channel != null;

  void sendBytes(List<int> bytes) {
    final ch = _channel;
    if (ch == null || !canSend) return;
    _touched();
    ch.sink.add(Uint8List.fromList(bytes));
  }

  /// 터미널 보기가 접지 않고 담을 열·줄. 키보드가 오르내리는 동안 프레임마다 바뀌므로 멈춘 뒤에 보낸다.
  void setViewport(int cols, int rows) {
    if (_viewSize == (cols, rows)) return;
    _viewSize = (cols, rows);
    _viewTimer?.cancel();
    _viewTimer = Timer(const Duration(milliseconds: 250), _syncView);
  }

  /// 터미널 보기가 보이는 동안 쥔다 — 대화 보기·명령 묶음에선 원본 격자가 폰 크기일 까닭이 없어 놓는다.
  set holdViewport(bool on) {
    if (_holdView == on) return;
    _holdView = on;
    // 터미널로 돌아온 것은 다시 보기 시작한 것이다 — 데스크톱에 내줬던 크기도 되찾는다.
    if (on) _yielded = false;
    _syncView();
  }

  /// 사람이 폰에서 이 칸을 눌렀다.
  void touch() => _touched();

  void _touched() {
    if (!_yielded) return;
    _yielded = false;
    // 자판이 오르내리는 중이면 멈춘 크기로 쥔다 — 그 사이엔 터미널 칸이 한 줄짜리인 프레임도 있다
    // (가상 아이폰 실측: 첫 키에 42×1 을 쥐었다가 곧 42×33).
    if (_viewTimer == null) _syncView();
  }

  void _syncView() {
    _viewTimer?.cancel();
    _viewTimer = null;
    if (!_canHold || _channel == null || state != TermState.connected) return;
    final want = _holdView && !_yielded ? _viewSize : null;
    if (want == _held) return;
    if (want == null) {
      _sendJson({'t': 'viewport', 'op': 'release'});
    } else {
      _sendJson({
        't': 'viewport',
        'op': _held == null ? 'acquire' : 'resize',
        'cols': want.$1,
        'rows': want.$2,
      });
    }
    _held = want;
  }

  void sendText(String text) => sendBytes(utf8.encode(text));

  /// 지난 내용을 앱이 굴리는 화면인가 — 대체 화면에 마우스 보고(SGR)를 켠 앱(Claude 전체 화면)은
  /// 터미널 스크롤백이 0 이라(2026-10-05 실기 「스크롤이 안 돼」) 손가락 세로 끌기를 휠로 넘긴다.
  bool get scrollsApp => grid.alt && grid.mouse && grid.mouseSgr;

  /// 데스크톱 휠과 같은 SGR(64 위·65 아래, `input.rs handle_wheel`). [lines] 가 양수면 위(지난 내용).
  /// 폰에서 굴린 것도 폰을 쓰는 것이라, 데스크톱에 내줬던 크기를 되찾는다.
  void wheel(int lines) {
    final ch = _channel;
    if (lines == 0 || ch == null || !canSend || !scrollsApp) return;
    _touched();
    // 줄이 아니라 그 pane 안인지가 중요하다 — 가운데는 Claude 의 대화 칸이다.
    final at = '${grid.cols ~/ 2 + 1};${grid.rows ~/ 2 + 1}';
    final one = '\x1b[<${lines > 0 ? 64 : 65};${at}M';
    ch.sink.add(Uint8List.fromList(utf8.encode(one * math.min(lines.abs(), 8))));
  }

  /// 방향키는 앱이 DECCKM 을 켰는지에 따라 SS3 여야 한다 — CSI 로 보내면 claude·vim
  /// 의 줄 이동이 조용히 무시된다.
  void arrow(String letter) =>
      sendText('${grid.appCursor ? '\x1bO' : '\x1b['}$letter');

  void ctrl(String key) {
    final c = key.toUpperCase().codeUnitAt(0);
    if (c >= 64 && c <= 95) sendBytes([c - 64]);
  }

  /// 답장 한 줄. 학생 pane 은 서버가 Enter 타이밍을 맡는 `send` 로, 웹 셸은
  /// 그 창구가 없어 소켓으로 직접.
  /// [chat] 이면 대화 보기의 입력 — 원본이 빈 입력칸에 넣는다(`Server.chatSend`).
  Future<void> reply(String text, {bool chat = false}) async {
    _touched();
    if (pane.isWebShell) {
      if (!canSend) throw const ServerException('다시 연결되면 보내 주세요.');
      sendText('$text\r');
      return;
    }
    if (chat) return server.chatSend(pane.id, text, machine: pane.machine);
    await server.send(pane.id, text, machine: pane.machine);
  }

  /// 글자 바로 뒤에 붙여 보내면 Ink 가 Enter 를 먹는다 — 서버 `send` 가 기다리는 것과 같은 틈.
  static const enterGap = Duration(milliseconds: 150);

  /// 사진을 붙여 둔 입력상자에 글을 더해 보낸다. [reply] 의 서버 `send` 는 상자를 Ctrl+U 로
  /// 비우고 붙이므로 먼저 들어간 `[Image #1]` 까지 지워 사진이 안 간다(2026-10-02 대화 보기 제보).
  Future<void> replyAfterAttachment(String text) async {
    if (!canSend) {
      throw const ServerException('연결이 끊겨 보내지 못했어요. 다시 연결되면 보내 주세요.');
    }
    _touched();
    // 앞 공백 — 붙인 자리표 바로 뒤에 붙으면 `[Image #1]글` 로 한 덩이가 된다.
    sendText('\x1b[200~ ${text.replaceAll('\x1b', '')}\x1b[201~');
    await sendTextAfter('\r', enterGap);
  }

  // The delayed Enter belongs to the socket that received the preceding text, not its replacement.
  Future<void> sendTextAfter(String text, Duration gap) async {
    if (!canSend) throw const ServerException('다시 연결되면 보내 주세요.');
    final generation = _generation;
    if (gap > Duration.zero) await Future<void>.delayed(gap);
    if (generation != _generation || !canSend) {
      throw const ServerException('연결이 바뀌어 Enter를 보내지 않았어요. 입력 내용을 확인해 주세요.');
    }
    sendText(text);
  }

  /// 앱이 뒤로 가면 우리가 먼저 닫는다 — iOS 가 소켓을 죽인 채 두면 복귀 때
  /// 「끊김」인지 판단이 늦다.
  void pause() {
    _paused = true;
    _retry?.cancel();
    _retry = null;
    // 쥔 크기는 소켓이 닫히며 서버가 놓는다.
    _closeChannel();
  }

  void resume() {
    if (_disposed || server.isClosed || state == TermState.gone) return;
    _paused = false;
    // 앱을 다시 앞으로 가져온 사람은 폰을 보고 있다 — 데스크톱에 내줬던 크기를 새 연결의 첫 악수에서 되찾는다.
    _yielded = false;
    _backoffSec = 1;
    // The native route can still say "direct" after iOS suspended it. Recover through the same
    // machine's gateway first; _return moves us back once direct proves it is alive.
    _gateway = true;
    _return.reset();
    state = TermState.connecting;
    connect();
  }

  void _sendJson(Map<String, Object?> m) {
    _channel?.sink.add(jsonEncode(m));
  }

  static List<List<Run>> _rows(Object? raw) => [
    if (raw is List)
      for (final row in raw)
        if (row is List)
          [
            for (final r in row)
              if (r is List && r.length >= 4) Run.parse(r),
          ],
  ];

  void _closeChannel() {
    _generation++;
    _return.stop();
    _opening?.cancel();
    _opening = null;
    _canHold = false;
    _held = null;
    _viewTimer?.cancel();
    _viewTimer = null;
    _sub?.cancel();
    _sub = null;
    _channel?.sink.close();
    _channel = null;
  }

  @override
  void dispose() {
    _disposed = true;
    _clearImages();
    server.removeCloseListener(_serverClosed);
    server.routeChanges?.removeListener(_routeChanged);
    NetworkWatch.instance.removeListener(networkChanged);
    _retry?.cancel();
    _closeChannel();
    super.dispose();
  }
}
