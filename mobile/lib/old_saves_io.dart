import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:path_provider/path_provider.dart';

import 'old_saves_stub.dart';

export 'old_saves_stub.dart' show OldSave, OldSaves;

OldSaves? openOldSaves(String scope) => IoOldSaves(scope);

class IoOldSaves implements OldSaves {
  IoOldSaves(this.scope, {Directory? root}) : _root = root;
  final String scope;
  Directory? _root;

  Future<Directory> _dir() async {
    final root = _root ??= Directory('${(await getApplicationSupportDirectory()).path}/offline-conversations');
    return Directory('${root.path}/${sha256.convert(utf8.encode(scope))}');
  }

  @override
  Future<List<OldSave>> list() async {
    final dir = await _dir();
    if (!await dir.exists()) return [];
    final out = <OldSave>[];
    await for (final file in dir.list(followLinks: false)) {
      if (file is! File || !file.path.endsWith('.json')) continue;
      try {
        final manifest = jsonDecode(await file.readAsString()) as Map<String, dynamic>;
        final e = manifest['entry'] as Map<String, dynamic>;
        out.add(OldSave(
          machineId: e['machine_id'] as String,
          surfaceKey: e['surface_key'] as String,
          source: e['source'] as String,
          harness: e['harness'] as String,
          name: e['name'] as String,
          title: e['title'] as String,
          cwd: e['cwd'] as String,
          offset: e['cursor'] as int,
          bytes: e['bytes'] as int,
          updatedAt: DateTime.fromMillisecondsSinceEpoch((e['updated_at'] as int) * 1000, isUtc: true),
          path: '${dir.path}/${e['id']}-${manifest['sha256']}.jsonl',
        ));
      } catch (_) {
        // 읽을 수 없는 머리는 셀 수도 없다. 비울 때 폴더째 지워진다.
      }
    }
    return out..sort((a, b) => b.updatedAt.compareTo(a.updatedAt));
  }

  @override
  Future<String> read(OldSave save) => File(save.path).readAsString();

  @override
  Future<void> clear() async {
    final dir = await _dir();
    if (await dir.exists()) await dir.delete(recursive: true);
  }
}
