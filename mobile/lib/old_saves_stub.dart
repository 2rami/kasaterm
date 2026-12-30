/// 대화를 통째로 저장하던 앱이 남긴 것 하나.
class OldSave {
  const OldSave({
    required this.machineId,
    required this.surfaceKey,
    required this.source,
    required this.harness,
    required this.name,
    required this.title,
    required this.cwd,
    required this.offset,
    required this.bytes,
    required this.updatedAt,
    required this.path,
  });

  final String machineId;
  final String surfaceKey;
  final String source;
  final String harness;
  final String name;
  final String title;
  final String cwd;
  final int offset;
  final int bytes;
  final DateTime updatedAt;
  final String path;

  String get displayTitle => title.trim().isNotEmpty ? title.trim() : name.trim().isNotEmpty ? name.trim() : '이름 없는 대화';

  /// 원본 기록이 있을 폴더(홈 기준). 이름에서 알 수 없으면 null.
  String? get folder {
    if (harness == 'claude') return '.claude/projects/${cwd.replaceAll(RegExp('[^A-Za-z0-9]'), '-')}';
    final day = RegExp(r'^rollout-(\d{4})-(\d\d)-(\d\d)T').firstMatch(source);
    return day == null ? null : '.codex/sessions/${day[1]}/${day[2]}/${day[3]}';
  }
}

/// 대화를 통째로 저장하던 앱(2026-12-30 까지)의 저장본. 원본이 지워져 이것밖에 없는 대화가 있을 수 있어, 사람이 비우기를 고를 때까지
/// 그대로 둔다. 모든 폰이 비우고 나면 이 파일들과 부르는 자리를 지운다.
abstract class OldSaves {
  Future<List<OldSave>> list();
  Future<String> read(OldSave save);
  Future<void> clear();
}

OldSaves? openOldSaves(String scope) => null;
