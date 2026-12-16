import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:path_provider/path_provider.dart';

import 'inline_media.dart';
import 'server.dart';

const mediaSavable = true;

/// 한꺼번에 묻는 조각 수. 관문 왕복을 겹쳐 큰 영상도 왕복 시간에 묶이지 않게 하되, 들고 있는 조각은 이만큼뿐이다.
const _window = 3;

/// 저장하려고 받은 사본은 `캐시/inline-save/<새 폴더>/<이름>` 에 둔다. 공유 시트가 끝나면 네이티브가 그 폴더를 지우고,
/// 시트 도중 앱이 죽어 남은 것은 다음 저장 때 하루 지난 것부터 걷는다. 재생 캐시(`inline-media`)와 섞지 않는다 —
/// 그쪽 정리는 완성본 크기만 보고 남긴다.
Future<Directory> _freshDir(Directory? root) async {
  final base =
      root ??
      Directory('${(await getApplicationCacheDirectory()).path}/inline-save');
  await base.create(recursive: true);
  final now = DateTime.now();
  try {
    await for (final e in base.list()) {
      if (e is Directory &&
          now.difference((await e.stat()).modified) > const Duration(days: 1)) {
        await e.delete(recursive: true);
      }
    }
  } on FileSystemException {
    // 걷기는 덤이다 — 못 걷어도 저장은 한다.
  }
  return base.createTemp('s');
}

/// 공유 시트에 보일 파일 이름. 종류를 확장자로 알아보는 곳(사진 앱·파일 앱)이 있어 소리·영상·PDF 는 확장자를 붙인다.
String saveName(InlineMedia m) {
  var leaf = m.title.replaceAll(RegExp(r'[\u0000-\u001f]'), '_');
  if (leaf == '.' || leaf == '..') leaf = 'file';
  final ext = switch (m.kind) {
    InlineMediaKind.audio || InlineMediaKind.video => m.extension,
    InlineMediaKind.pdf => 'pdf',
    _ => null,
  };
  if (ext != null && !leaf.toLowerCase().endsWith('.$ext')) leaf = '$leaf.$ext';
  if (leaf.length > 180) leaf = leaf.substring(leaf.length - 180);
  return leaf;
}

class _DigestSink implements Sink<Digest> {
  Digest? value;
  @override
  void add(Digest data) => value = data;
  @override
  void close() {}
}

/// 원본 기기의 등록물 전체를 조각으로 받아 새 폴더의 파일로 쓰고 등록 sha256 과 맞을 때만 그 경로를 준다.
/// 재생과 같은 인증된 조각 API 라 32MB 파일 링크 상한과 무관하고, 끝에 moov 가 있는 영상도 순서대로 다 받는다.
/// [stop] 이 끝나면 받던 요청을 끊고 받던 파일을 지운다.
Future<String> downloadInlineMedia({
  required Server server,
  required String id,
  required String? machine,
  required InlineMedia media,
  required int chunk,
  required void Function(int got) progress,
  required Future<void> stop,
  Directory? root,
}) async {
  final dir = await _freshDir(root);
  final file = File('${dir.path}/${saveName(media)}');
  final cut = Completer<void>();
  var stopped = false;
  stop.whenComplete(() {
    stopped = true;
    if (!cut.isCompleted) cut.complete();
  });

  Future<Uint8List> piece(int offset, int length) async {
    for (var attempt = 0; ; attempt++) {
      try {
        return await server.inlineMediaChunk(
          id,
          offset: offset,
          length: length,
          machine: machine,
          abort: cut.future,
        );
      } on ServerException catch (e) {
        // 끊김·시간 초과·5xx 만 다시 묻는다. 없거나 권한 없는 것은 몇 번을 물어도 같다.
        final status = e.status;
        final again = status == null || status >= 500;
        if (stopped || !again || attempt >= 2) rethrow;
        await Future<void>.delayed(Duration(milliseconds: 500 * (attempt + 1)));
        if (stopped) rethrow;
      }
    }
  }

  final hash = _DigestSink();
  final digest = sha256.startChunkedConversion(hash);
  RandomAccessFile? out;
  final queue = <Future<Uint8List>>[];
  var asked = 0;
  void fill() {
    while (queue.length < _window && asked < media.size) {
      final length = min(chunk, media.size - asked);
      queue.add(piece(asked, length)..ignore());
      asked += length;
    }
  }

  try {
    out = await file.open(mode: FileMode.writeOnly);
    var got = 0;
    fill();
    while (queue.isNotEmpty) {
      final bytes = await queue.removeAt(0);
      if (stopped) throw const SaveFailure('저장을 멈췄어요');
      digest.add(bytes);
      await out.writeFrom(bytes);
      got += bytes.length;
      progress(got);
      fill();
    }
    digest.close();
    await out.flush();
    await out.close();
    out = null;
    if (got != media.size || '${hash.value}' != media.sha256) {
      throw const SaveFailure('받은 내용이 원본과 달라 저장하지 않았어요');
    }
    return file.path;
  } on FileSystemException catch (e) {
    if (!cut.isCompleted) cut.complete();
    await _drop(out, dir);
    // ENOSPC — iOS·맥 모두 28.
    throw SaveFailure(
      e.osError?.errorCode == 28 ? '폰 저장 공간이 모자라요' : '받은 파일을 쓰지 못했어요',
    );
  } catch (_) {
    if (!cut.isCompleted) cut.complete();
    await _drop(out, dir);
    rethrow;
  }
}

Future<void> _drop(RandomAccessFile? out, Directory dir) async {
  try {
    await out?.close();
  } catch (_) {}
  try {
    await dir.delete(recursive: true);
  } catch (_) {}
}

/// 이미 들고 있는 그림을 새 폴더의 파일로 쓴다.
Future<String> writeSaveBytes(
  String name,
  Uint8List bytes, {
  Directory? root,
}) async {
  final dir = await _freshDir(root);
  final file = File('${dir.path}/$name');
  try {
    await file.writeAsBytes(bytes, flush: true);
  } on FileSystemException catch (e) {
    await _drop(null, dir);
    throw SaveFailure(
      e.osError?.errorCode == 28 ? '폰 저장 공간이 모자라요' : '그림을 파일로 쓰지 못했어요',
    );
  }
  return file.path;
}

/// 공유 시트에 넘기지 못한 사본을 지운다. 저장용 새 폴더 안의 것만 — 재생 캐시의 완성본은 건드리지 않는다.
Future<void> discardSaved(String path) async {
  final dir = File(path).parent;
  if (dir.parent.path.endsWith('/inline-save')) {
    try {
      await dir.delete(recursive: true);
    } catch (_) {}
  }
}
