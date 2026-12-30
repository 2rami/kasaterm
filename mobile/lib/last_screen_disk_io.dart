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

  Future<List<File>> _newest(Directory dir) async {
    if (!await dir.exists()) return [];
    final files = [
      await for (final f in dir.list(followLinks: false))
        if (f is File && f.path.endsWith('.jsonl')) (f, await f.lastModified()),
    ]..sort((a, b) => b.$2.compareTo(a.$2));
    return [for (final (file, _) in files) file];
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
    var used = 0;
    for (final file in await _newest(dir)) {
      used += await file.length();
      if (used > maxBytes) await file.delete();
    }
  }

  @override
  Future<List<String>> heads(String scope) async => [
    for (final file in await _newest(await _dir(scope)))
      await file.openRead().transform(utf8.decoder).transform(const LineSplitter()).firstWhere((_) => true, orElse: () => ''),
  ];
}
