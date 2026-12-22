// 저장은 원본을 앱 캐시의 새 폴더에 받아 iOS 공유 시트로 넘긴다. 웹 버전에는 그 파일도 시트도 없다 — lib 은 dart:io 를
// 직접 들이지 않는다(README 「지킬 것」).
export 'inline_save_files_stub.dart'
    if (dart.library.io) 'inline_save_files_io.dart';
