import 'dart:async';

import 'package:web_socket_channel/web_socket_channel.dart';

/// 관문으로 물러난 소켓을 직통으로 되돌린다.
///
/// 앱이 깨어나거나 망이 바뀌면 화면 소켓은 관문부터 붙는다. 직통이 그 사이 끊긴 적이 없으면 길이 바뀌었다는 알림도
/// 오지 않아, 이것이 없으면 설정은 「직통」이라면서 화면은 끝까지 관문으로 온다.
///
/// 입구는 죽은 길도 한동안 「직통」이라 답한다. 그래서 소켓을 곁에 하나 더 열어 첫 화면이 실제로 온 뒤에만 옮기고, 안 오면
/// 붙어 있던 관문 소켓은 건드리지 않는다.
class DirectReturn {
  DirectReturn({required this.open, required this.move, required this.wait});

  /// 지금 직통이면 시험 소켓, 아니면 null.
  final WebSocketChannel? Function() open;
  final void Function() move;

  /// 시험 소켓의 첫 화면을 기다리는 시간.
  final Duration wait;

  static const _first = Duration(seconds: 1);
  static const _most = Duration(minutes: 1);

  Duration _gap = _first;
  Timer? _next;
  int _turn = 0;

  /// 관문 소켓에 화면이 왔다. 소켓 하나에 여러 번 불러도 한 번만 건다.
  void start() {
    if (_next != null) return;
    final turn = _turn;
    _next = Timer(_gap, () => _try(turn));
    // 옮겼다가 곧 다시 물러나기를 되풀이하는 망에서 오가는 간격도 벌어지게, 성공해도 되돌리지 않는다.
    _gap = _gap * 2 > _most ? _most : _gap * 2;
  }

  /// 소켓을 닫았다.
  void stop() {
    _turn++;
    _next?.cancel();
    _next = null;
  }

  /// 사람이 돌아왔거나 망이 바뀌었다 — 처음 간격부터 다시.
  void reset() => _gap = _first;

  Future<void> _try(int turn) async {
    final probe = open();
    final alive = probe != null && await _speaks(probe);
    if (turn != _turn) return;
    _next = null;
    alive ? move() : start();
  }

  Future<bool> _speaks(WebSocketChannel ch) async {
    final said = Completer<bool>();
    void tell(bool alive) {
      if (!said.isCompleted) said.complete(alive);
    }

    final sub = ch.stream.listen(
      (_) => tell(true),
      onError: (Object _) => tell(false),
      onDone: () => tell(false),
      cancelOnError: true,
    );
    unawaited(ch.ready.then<void>((_) {}, onError: (Object _) => tell(false)));
    final alive = await said.future.timeout(wait, onTimeout: () => false);
    unawaited(sub.cancel());
    unawaited(ch.sink.close());
    return alive;
  }
}
