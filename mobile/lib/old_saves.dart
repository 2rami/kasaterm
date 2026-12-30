import 'old_saves_stub.dart';
import 'server.dart';

export 'old_saves_stub.dart' if (dart.library.io) 'old_saves_io.dart';

/// 원본 기록이 그 기기에 없는 저장본들과, 기기에 못 닿아 모르는 수.
///
/// 기록이 있을 폴더부터 보고, 거기 없으면 그 기기의 기록 폴더를 다 훑는다 — 작업 폴더를 옮긴 대화는 저장본의 `cwd` 와 다른 폴더에
/// 있다.
Future<({List<OldSave> gone, int unknown})> findGone(Server server, List<OldSave> saves) async {
  final gone = <OldSave>[];
  var unknown = 0;
  final byMachine = <String, List<OldSave>>{};
  for (final s in saves) {
    (byMachine[s.machineId] ??= []).add(s);
  }
  for (final MapEntry(key: id, value: mine) in byMachine.entries) {
    final machine = '~$id';
    try {
      final home = await server.homeDir(machine: machine);
      Future<Set<String>> names(String folder) async {
        try {
          return {for (final e in await server.shellTree('$home/$folder', machine: machine, git: false)) e.name};
        } on ServerException {
          return const {}; // 없는 폴더도 거절로 온다. 기기가 끊긴 것이면 아래 homeDir 가 다시 가른다.
        }
      }

      final folders = <String, Set<String>>{};
      final missing = <OldSave>[];
      for (final s in mine) {
        final folder = s.folder;
        if (folder == null || !(folders[folder] ??= await names(folder)).contains(s.source)) missing.add(s);
      }
      if (missing.any((s) => s.harness == 'claude')) {
        final all = <String>{};
        for (final project in await names('.claude/projects')) {
          all.addAll(folders['.claude/projects/$project'] ??= await names('.claude/projects/$project'));
        }
        missing.removeWhere((s) => all.contains(s.source));
      }
      await server.homeDir(machine: machine);
      gone.addAll(missing);
    } on ServerException {
      unknown += mine.length;
    }
  }
  return (gone: gone, unknown: unknown);
}
