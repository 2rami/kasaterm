import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:flutter_web_plugins/url_strategy.dart';
import 'package:http/http.dart' as http;
import 'package:stream_channel/stream_channel.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

import 'share_link.dart';

/// `web/share_link.js` 가 걸어 두는 손잡이.
@JS('kasaShare')
external _Share? get _share;

extension type _Share(JSObject _) implements JSObject {
  external bool link();
  external bool asked();
  external _Link start(JSFunction tell);
}

extension type _Link(JSObject _) implements JSObject {
  external JSPromise<_Answer> ask(String method, String path, String query, JSUint8Array body);
  external _Socket socket(String path, String query, JSFunction hear, JSFunction closed);
}

extension type _Answer(JSObject _) implements JSObject {
  external int get status;
  external String? get type;
  external JSArray<JSUint8Array> get parts;
}

extension type _Socket(JSObject _) implements JSObject {
  external void send(JSAny data);
  external void close();
}

/// 주소에 링크가 실렸으면 그 줄을 연다. 실렸는데 모양이 틀렸으면 닫힌 링크로 보인다.
ShareLine? openShareLine() {
  final share = _share;
  if (share == null || !share.asked()) return null;
  // 앱이 주소의 `#` 뒤를 제 화면 이름으로 바꾸면 새로 고침한 쪽이 링크를 잃는다.
  setUrlStrategy(null);
  return ShareLine.current = _WebLine(share);
}

class _WebLine implements ShareLine {
  _WebLine(_Share share) {
    if (!share.link()) {
      access.apply(const {'state': 'over', 'why': 'closed'});
      return;
    }
    _link = share.start(((JSString said) => access.apply((jsonDecode(said.toDart) as Map).cast<String, Object?>())).toJS);
  }

  _Link? _link;

  @override
  final access = ShareAccess();

  @override
  late final http.Client client = _LineClient(this);

  static String _query(Uri uri) => jsonEncode(uri.queryParameters);
  static String _path(Uri uri) => uri.path.replaceFirst('/', '');

  @override
  WebSocketChannel socket(Uri uri) => _LineSocket(_link!, _path(uri), _query(uri));
}

class _LineClient extends http.BaseClient {
  _LineClient(this._line);

  final _WebLine _line;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final link = _line._link;
    if (link == null) throw http.ClientException('닫힌 링크예요', request.url);
    final body = await request.finalize().toBytes();
    final answer = await link.ask(request.method, _WebLine._path(request.url), _WebLine._query(request.url), body.toJS).toDart;
    if (answer.status == 0) throw http.ClientException('컴퓨터에 닿지 못했어요', request.url);
    final parts = [for (final part in answer.parts.toDart) part.toDart];
    return http.StreamedResponse(
      Stream.fromIterable(parts),
      answer.status,
      contentLength: parts.fold<int>(0, (n, part) => n + part.length),
      headers: {'content-type': ?answer.type},
      request: request,
    );
  }
}

class _LineSocket with StreamChannelMixin<Object?> implements WebSocketChannel {
  _LineSocket(_Link link, String path, String query) {
    _socket = link.socket(
      path,
      query,
      ((JSAny data) => _in.add(data.isA<JSString>() ? (data as JSString).toDart : (data as JSUint8Array).toDart)).toJS,
      (() => unawaited(_in.close())).toJS,
    );
  }

  late final _Socket _socket;
  final _in = StreamController<Object?>();

  @override
  Stream<Object?> get stream => _in.stream;

  @override
  late final WebSocketSink sink = _LineSink(this);

  /// 붙었는지는 첫 화면이 온 것으로 안다 — 앱이 그 시간을 따로 잰다.
  @override
  Future<void> get ready => Future.value();

  @override
  int? get closeCode => null;
  @override
  String? get closeReason => null;
  @override
  String? get protocol => null;
}

class _LineSink implements WebSocketSink {
  _LineSink(this._of);

  final _LineSocket _of;
  final _done = Completer<void>();

  @override
  void add(Object? data) {
    if (_done.isCompleted) return;
    if (data is String) _of._socket.send(data.toJS);
    if (data is List<int>) _of._socket.send(Uint8List.fromList(data).toJS);
  }

  @override
  void addError(Object error, [StackTrace? stackTrace]) {}

  @override
  Future<void> addStream(Stream<Object?> stream) => stream.forEach(add);

  @override
  Future<void> close([int? closeCode, String? closeReason]) async {
    if (_done.isCompleted) return;
    _done.complete();
    _of._socket.close();
    unawaited(_of._in.close());
  }

  @override
  Future<void> get done => _done.future;
}
