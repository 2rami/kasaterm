import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// 입력줄에 붙일 이 폰의 파일 — 고른 것의 사본이 앱 임시 폴더에 있다.
class LocalFile {
  const LocalFile(this.name, this.path, {this.image = false});
  final String name;
  final String path;

  /// 그림이면 사진처럼 붙인다(학생이 그림으로 본다).
  final bool image;
}

/// 다른 앱의 「공유」로 넘어온 것 — 파일들과 글(웹 주소 포함).
class SharedDrop {
  const SharedDrop({this.text = '', this.files = const []});
  final String text;
  final List<LocalFile> files;
  bool get isEmpty => text.trim().isEmpty && files.isEmpty;
}

const _channel = MethodChannel('kasaterm/attach');

/// 파일 고르기는 iOS 문서 창이다 — 웹에는 없다.
bool get canPickFiles => !kIsWeb && defaultTargetPlatform == TargetPlatform.iOS;

Future<List<LocalFile>> pickAttachmentFiles() async {
  final picked = await _channel.invokeListMethod<Object?>('pickFiles') ?? const [];
  return [
    for (final f in picked)
      if (f is Map && f['name'] is String && f['path'] is String) LocalFile(f['name'] as String, f['path'] as String),
  ];
}

/// 공유 확장이 넘겼는데 링크로는 못 온 묶음의 id. 확장이 앱을 못 열면 사람이 직접 연 앱이 이것으로 이어받는다.
Future<String?> pendingShare() async {
  if (kIsWeb || defaultTargetPlatform != TargetPlatform.iOS) return null;
  try {
    return await _channel.invokeMethod<String>('pendingShare');
  } on MissingPluginException {
    return null;
  }
}

/// 공유 확장이 [id] 로 넘긴 것을 꺼낸다(한 번만 — 꺼내면 비운다). 다른 공유의 것이거나 없으면 null.
Future<SharedDrop?> takeSharedDrop(String id) async {
  if (kIsWeb) return null;
  final got = await _channel.invokeMapMethod<String, Object?>('takeShared', {'id': id});
  if (got == null) return null;
  final files = got['files'];
  return SharedDrop(
    text: got['text'] as String? ?? '',
    files: [
      if (files is List)
        for (final f in files)
          if (f is Map && f['name'] is String && f['path'] is String)
            LocalFile(f['name'] as String, f['path'] as String, image: f['image'] == true),
    ],
  );
}
