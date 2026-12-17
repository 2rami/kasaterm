import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'inline_media.dart';
import 'inline_save_files.dart';
import 'look.dart';
import 'server.dart';
import 'glyphs.dart';

/// 저장할 때 원본 기기에 한 번에 묻는 구간. 재생(512KiB)보다 크게 — 저장은 첫 화면이 아니라 다 받는 시간이 중요하다.
/// 서버 상한은 8MiB.
const inlineSaveChunk = 4 * 1024 * 1024;

typedef MediaDownload =
    Future<String> Function({
      required Server server,
      required String id,
      required String? machine,
      required InlineMedia media,
      required int chunk,
      required void Function(int got) progress,
      required Future<void> stop,
    });

typedef BytesWrite = Future<String> Function(String name, Uint8List bytes);

/// 네이티브 공유 시트의 결과 — `completed`·`activity`(UIActivity.ActivityType)·`error`.
typedef FileShare =
    Future<Map<Object?, Object?>?> Function(
      String path, {
      required bool owned,
      Rect? anchor,
    });

/// [owned] 면 시트가 끝난 뒤 네이티브가 그 파일의 폴더를 지운다(저장하려고 받은 사본). 재생 캐시의 완성본은 false.
Future<Map<Object?, Object?>?> shareResultFile(
  String path, {
  required bool owned,
  Rect? anchor,
}) => const MethodChannel('kasaterm/file_preview')
    .invokeMethod<Map<Object?, Object?>>('share', {
      'path': path,
      'owned': owned,
      if (anchor != null) ...{
        'x': anchor.left,
        'y': anchor.top,
        'w': anchor.width,
        'h': anchor.height,
      },
    });

/// 대화 카드의 결과물(그림·영상·음성·PDF·파일)을 폰에 저장한다. 원본 전체를 받아 iOS 공유 시트로 넘긴다 — 시트의
/// 「비디오 저장」「이미지 저장」이 사진 앱, 「파일에 저장」이 파일 앱이다. 마크다운 파일 링크가 Quick Look 의 공유
/// 단추로 저장되던 것과 같은 길을, 32MB 상한 없이 카드에서 바로 연다.
///
/// 진행은 카드 열쇠(`km:<기기>:<id>`·`ki:<기기>:<id>`)로 들고 있어 카드·플레이어·크게 보기가 같은 고리를 본다.
class InlineSaver {
  InlineSaver({
    MediaDownload? download,
    BytesWrite? write,
    FileShare? share,
    Future<void> Function(String path)? discard,
    this.chunk = inlineSaveChunk,
    this.savable = mediaSavable,
  }) : _download = download ?? downloadInlineMedia,
       _write = write ?? writeSaveBytes,
       _share = share ?? shareResultFile,
       _discard = discard ?? discardSaved;

  static InlineSaver instance = InlineSaver();

  @visibleForTesting
  static void debugReset(InlineSaver saver) => instance = saver;

  final MediaDownload _download;
  final BytesWrite _write;
  final FileShare _share;
  final Future<void> Function(String path) _discard;
  final int chunk;
  final bool savable;

  /// 저장 중인 카드 — 값은 받은 비율(0~1), null 이면 다 받고 공유 시트에 있다.
  final jobs = ValueNotifier<Map<String, double?>>(const {});
  final _stops = <String, Completer<void>>{};

  bool busy(String key) => jobs.value.containsKey(key);

  void _set(String key, double? at) => jobs.value = {...jobs.value, key: at};

  void _clear(String key) {
    _stops.remove(key);
    jobs.value = {...jobs.value}..remove(key);
  }

  /// 받는 중이면 멈춘다. 공유 시트에 넘긴 뒤에는 시트가 닫기를 맡는다.
  void cancel(String key) {
    final stop = _stops[key];
    if (stop != null && !stop.isCompleted) stop.complete();
  }

  Future<void> saveMedia(
    BuildContext context, {
    required String key,
    required Server server,
    required String id,
    required String? machine,
    required InlineMedia media,
    Rect? anchor,
  }) async {
    if (busy(key)) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (!savable) {
      _tell(messenger, '이 화면에서는 저장할 수 없어요. 앱에서 열어 주세요');
      return;
    }
    final stop = Completer<void>();
    _stops[key] = stop;
    _set(key, 0);
    final String path;
    final bool owned;
    try {
      final done = await (await InlineMediaHub.instance.store)?.finished(media);
      if (done != null) {
        path = done;
        owned = false;
      } else {
        path = await _download(
          server: server,
          id: id,
          machine: machine,
          media: media,
          chunk: chunk,
          progress: (got) {
            if (!stop.isCompleted) _set(key, got / media.size);
          },
          stop: stop.future,
        );
        owned = true;
      }
    } catch (e) {
      _clear(key);
      _tell(
        messenger,
        stop.isCompleted ? '저장을 멈췄어요' : '저장하지 못했어요 · ${_reason(e)}',
      );
      return;
    }
    if (stop.isCompleted) {
      // 다 받은 순간에 멈춤을 눌렀어도 뜻은 멈춤이다.
      if (owned) await _discard(path);
      _clear(key);
      _tell(messenger, '저장을 멈췄어요');
      return;
    }
    _stops.remove(key);
    _set(key, null);
    await _hand(messenger, key, path, owned: owned, anchor: anchor);
  }

  /// 이미 받아 둔 그림 — 받을 것이 없으니 곧바로 시트를 연다.
  Future<void> saveBytes(
    BuildContext context, {
    required String key,
    required String name,
    required Uint8List bytes,
    Rect? anchor,
  }) async {
    if (busy(key)) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (!savable) {
      _tell(messenger, '이 화면에서는 저장할 수 없어요. 앱에서 열어 주세요');
      return;
    }
    _set(key, null);
    final String path;
    try {
      path = await _write(name, bytes);
    } catch (e) {
      _clear(key);
      _tell(messenger, '저장하지 못했어요 · ${_reason(e)}');
      return;
    }
    await _hand(messenger, key, path, owned: true, anchor: anchor);
  }

  Future<void> _hand(
    ScaffoldMessengerState? messenger,
    String key,
    String path, {
    required bool owned,
    Rect? anchor,
  }) async {
    try {
      _tell(
        messenger,
        shareOutcome(await _share(path, owned: owned, anchor: anchor)),
      );
    } on PlatformException catch (e) {
      _tell(messenger, e.message ?? '저장할 곳을 고르는 창을 열지 못했어요');
    } on MissingPluginException {
      if (owned) await _discard(path);
      _tell(messenger, '이 기기는 저장을 지원하지 않아요');
    } finally {
      _clear(key);
    }
  }

  static String _reason(Object e) => switch (e) {
    ServerException(:final message) => message,
    SaveFailure(:final message) => message,
    UnsupportedError() => '이 화면에서는 저장할 수 없어요',
    _ => '원본 기기에서 받다 끊겼어요',
  };

  static void _tell(ScaffoldMessengerState? messenger, String? text) {
    if (messenger == null || text == null || !messenger.mounted) return;
    messenger
      ..hideCurrentSnackBar()
      ..showSnackBar(SnackBar(content: Text(text)));
  }
}

/// 공유 시트가 끝난 뒤의 한 줄. 사람이 시트를 그냥 닫았으면 말하지 않는다.
@visibleForTesting
String? shareOutcome(Map<Object?, Object?>? r) {
  if (r == null) return null;
  final error = r['error'];
  if (error is String && error.isNotEmpty) return '저장하지 못했어요 · $error';
  if (r['completed'] != true) return null;
  final activity = '${r['activity'] ?? ''}';
  if (activity.endsWith('SaveToCameraRoll')) return '사진 앱에 저장했어요';
  if (activity.contains('SaveToFiles')) return '파일 앱에 저장했어요';
  return null;
}

/// 그림 결과의 파일 이름 — 받은 바이트의 머리로 형식을 본다(움직이는 그림은 원본 GIF·WebP 를 받는다).
String inlineImageName(String id, Uint8List bytes) {
  bool starts(List<int> sig, [int at = 0]) {
    if (bytes.length < at + sig.length) return false;
    for (var i = 0; i < sig.length; i++) {
      if (bytes[at + i] != sig[i]) return false;
    }
    return true;
  }

  final ext = starts(const [0x47, 0x49, 0x46])
      ? 'gif'
      : starts(const [0x52, 0x49, 0x46, 0x46]) &&
            starts(const [0x57, 0x45, 0x42, 0x50], 8)
      ? 'webp'
      : starts(const [0xff, 0xd8, 0xff])
      ? 'jpg'
      : 'png';
  return 'kasaterm-$id.$ext';
}

/// 저장하는 동안 카드 둘째 줄 뒤에 붙는 말. 저장 중이 아니면 null.
String? saveProgressLabel(Map<String, double?> jobs, String key) {
  if (!jobs.containsKey(key)) return null;
  final at = jobs[key];
  return at == null ? '저장할 곳 고르는 중' : '저장하는 중 ${(at * 100).floor()}%';
}

/// 결과물 저장 단추(`download`). 받는 동안은 받은 비율의 고리가 되고, 그때 누르면 멈춘다. 공유 시트가 떠 있는 동안은
/// 돌기만 하고 눌리지 않는다.
class InlineSaveButton extends StatelessWidget {
  const InlineSaveButton({
    super.key,
    required this.saveKey,
    required this.onSave,
    this.color,
    this.backdrop,
  });
  final String saveKey;

  /// 누른 단추의 문맥과 화면 사각형 — 아이패드 공유 시트가 이 자리에서 뜬다.
  final void Function(BuildContext context, Rect anchor) onSave;
  final Color? color;

  /// 그림 위에 얹을 때의 바탕 원 — 카드 눈과 같다.
  final Color? backdrop;

  @override
  Widget build(BuildContext context) {
    final saver = InlineSaver.instance;
    return ValueListenableBuilder<Map<String, double?>>(
      valueListenable: saver.jobs,
      builder: (context, jobs, _) {
        final busy = jobs.containsKey(saveKey);
        final at = jobs[saveKey];
        final ink = color ?? Theme.of(context).colorScheme.onSurfaceVariant;
        return IconButton(
          tooltip: !busy ? '저장' : (at == null ? '저장할 곳 고르는 중' : '저장 멈추기'),
          onPressed: busy && at == null
              ? null
              : () {
                  if (busy) return saver.cancel(saveKey);
                  final box = context.findRenderObject() as RenderBox?;
                  final anchor = box == null || !box.hasSize
                      ? Rect.zero
                      : box.localToGlobal(Offset.zero) & box.size;
                  onSave(context, anchor);
                },
          padding: EdgeInsets.zero,
          constraints: const BoxConstraints.tightFor(
            width: Look.tap,
            height: Look.tap,
          ),
          // 누름 자리는 그린 44 그대로 — 머티리얼 기본 48 덧대기는 카드 모서리 자리를 어긋나게 한다.
          style: IconButton.styleFrom(
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            backgroundColor: backdrop,
            disabledBackgroundColor: backdrop,
          ),
          icon: busy
              ? SizedBox.square(
                  dimension: Look.iconSize,
                  child: CircularProgressIndicator(
                    value: at,
                    strokeWidth: 2.5,
                    color: ink,
                    backgroundColor: ink.withValues(alpha: 0.2),
                    semanticsLabel: '저장',
                  ),
                )
              : Icon(Glyphs.download_rounded, size: Look.iconSize, color: ink),
        );
      },
    );
  }
}
