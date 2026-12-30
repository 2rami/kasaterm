/// 마지막 화면 파일들. 첫 줄은 목록에 쓰는 머리, 그 뒤는 대화 조각이다 — 목록은 머리만 읽는다.
abstract class LastScreenDisk {
  Future<String?> read(String scope, String key);
  Future<void> write(String scope, String key, String text);

  /// 범위의 머리 전부, 최근에 쓴 것부터.
  Future<List<String>> heads(String scope);
}

/// 파일이 없는 버전(웹)은 마지막 화면을 두지 않는다.
LastScreenDisk? openLastScreenDisk() => null;
