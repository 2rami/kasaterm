import 'dart:typed_data';

import 'inline_media.dart';
import 'server.dart';

const mediaSavable = false;

Future<String> downloadInlineMedia({
  required Server server,
  required String id,
  required String? machine,
  required InlineMedia media,
  required int chunk,
  required void Function(int got) progress,
  required Future<void> stop,
}) => throw UnsupportedError('이 버전은 파일을 저장하지 못해요');

Future<String> writeSaveBytes(String name, Uint8List bytes) =>
    throw UnsupportedError('이 버전은 파일을 저장하지 못해요');

Future<void> discardSaved(String path) async {}
