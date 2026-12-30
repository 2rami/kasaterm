/// 링크로 보기(docs/share-link.md) — 이 앱을 웹으로 뽑아 앱도 로그인도 없는 폰 브라우저에서 연다. 앱의 HTTP 와 소켓이 지나는
/// 한 자리([Server]·`connectTermSocket`)를 잠긴 줄 하나로 바꿔 끼울 뿐, 화면은 앱의 것 그대로다.
library;

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:web_socket_channel/web_socket_channel.dart';

export 'share_link_stub.dart' if (dart.library.js_interop) 'share_link_web.dart' show openShareLine;

enum ShareStage { joining, waiting, open, lost, over }

/// 컴퓨터가 이 폰에 허락한 것. 막는 것은 컴퓨터이고, 여기 값은 못 하는 단추를 숨기는 데만 쓴다.
class ShareAccess extends ChangeNotifier {
  ShareStage stage = ShareStage.joining;

  /// 컴퓨터 화면의 숫자와 맞춰 볼 두 자리.
  int? number;
  String scope = 'pane';
  bool reply = false;
  bool touch = false;

  /// 끝난 까닭 — closed · taken · refused.
  String why = 'closed';

  /// 한 번이라도 열렸나. 그 뒤의 끊김은 화면을 걷지 않고 다시 붙기를 기다린다.
  bool opened = false;

  bool get wide => scope != 'pane';

  void apply(Map<String, Object?> said) {
    stage = switch (said['state']) {
      'waiting' => ShareStage.waiting,
      'open' => ShareStage.open,
      'over' => ShareStage.over,
      _ => ShareStage.lost,
    };
    number = (said['number'] as num?)?.toInt() ?? number;
    scope = said['scope'] as String? ?? scope;
    why = said['why'] as String? ?? why;
    if (said['allow'] case final Map<Object?, Object?> allow) {
      reply = allow['reply'] == true;
      touch = allow['touch'] == true;
    }
    opened = opened || stage == ShareStage.open;
    notifyListeners();
  }
}

abstract class ShareLine {
  /// 실제로는 없는 자리다. 줄을 거치지 않은 요청이 새어 나가도 아무 데도 닿지 않는다.
  static final root = Uri.parse('https://share.invalid/');

  /// 지금 열린 줄. 한 쪽에 링크는 하나다.
  static ShareLine? current;

  ShareAccess get access;
  http.Client get client;
  WebSocketChannel socket(Uri uri);
}
