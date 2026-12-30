import 'dart:convert';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

import 'last_screen_disk_stub.dart';

export 'last_screen_disk_stub.dart' show LastScreenDisk;

LastScreenDisk? openLastScreenDisk() => IoLastScreenDisk();

/// OS 가 비우는 Cache 대신 Application Support — 비행기 모드에서 앱을 새로 켜도 남아 있어야 한다.
class IoLastScreenDisk implements LastScreenDisk {
  IoLastScreenDisk({Directory? root, this.maxBytes = 64 << 20}) : _root = root;
  Directory? _root;

  /// 한 연결의 화면을 모두 더한 한도. 넘으면 오래 안 본 것부터 지운다.
  final int maxBytes;

  Future<Directory> _dir(String scope) async {
    final root = _root ??= Directory('${(await getApplicationSupportDirectory()).path}/last-screens');
    return Directory('${root.path}/$scope');
  }

  Future<List<File>> _files(Directory dir) async => [
    if (await dir.exists())
      await for (final f in dir.list(followLinks: false))
        if (f is File && f.path.endsWith('.jsonl')) f,
  ];

  Future<String> _head(File file) =>
      file.openRead().transform(utf8.decoder).transform(const LineSplitter()).firstWhere((_) => true, orElse: () => '');

  /// 파일 고친 때로 재면 예전 저장본에서 옮겨 온 옛 화면이 최근 것이 된다. 읽을 수 없는 파일은 0 이라 먼저 지워진다.
  Future<int> _seenAt(File file) async {
    try {
      return (jsonDecode(await _head(file)) as Map)['seen_at'] as int;
    } catch (_) {
      return 0;
    }
  }

  @override
  Future<String?> read(String scope, String key) async {
    final file = File('${(await _dir(scope)).path}/$key.jsonl');
    return await file.exists() ? file.readAsString() : null;
  }

  @override
  Future<void> write(String scope, String key, String text) async {
    final dir = await _dir(scope);
    await dir.create(recursive: true);
    final tmp = File('${dir.path}/$key.tmp');
    await tmp.writeAsString(text, flush: true);
    await tmp.rename('${dir.path}/$key.jsonl');
    final files = [for (final file in await _files(dir)) (file, await file.length())];
    var used = files.fold(0, (sum, f) => sum + f.$2);
    if (used <= maxBytes) return;
    final oldest = [for (final (file, size) in files) (file, size, await _seenAt(file))]..sort((a, b) => a.$3.compareTo(b.$3));
    for (final (file, size, _) in oldest) {
      if (used <= maxBytes) break;
      await file.delete();
      used -= size;
    }
  }

  @override
  Future<List<String>> heads(String scope) async => [for (final file in await _files(await _dir(scope))) await _head(file)];
}
