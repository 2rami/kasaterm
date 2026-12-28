import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_menu.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/server.dart';

Pane pane(String id, int window, {String status = 'idle', String name = 'a'}) =>
    Pane(
      id: id,
      name: name,
      title: '',
      status: status,
      window: window,
      cwd: '/',
    );

void main() {
  filterTests();
  test('거울(다른 기기 방의 보기 창)은 이 기기 방으로 안 선다', () {
    final mirror = Pane(
      id: '%9',
      name: '시오',
      title: '',
      status: 'working',
      window: 1,
      cwd: '/',
      mirrorOf: '맥북',
    );
    final rooms = HubModel.rooms([pane('%1', 0), mirror], const ['첫 방']);
    expect(rooms.map((r) => r.title), ['첫 방']);
    expect(rooms[0].panes.map((p) => p.id), ['%1']);
  });
  test('방마다 배치가 붙고, 배치 없는 방은 목록만', () {
    final layouts = [
      WindowLayout.fromJson({
        'idx': 1,
        'active': false,
        'aspect': 1.75,
        'panes': [
          {'surface_id': '%3', 'x': 0, 'y': 0, 'w': 50, 'h': 100},
          {'surface_id': '%4', 'x': 50, 'y': 0, 'w': 50, 'h': 100},
          {'x': 0, 'y': 0, 'w': 1, 'h': 1},
        ],
      }),
    ];
    final rooms = HubModel.rooms(
      [pane('%1', 0), pane('%3', 1, status: 'waiting'), pane('%4', 1)],
      const ['첫 방'],
      layouts,
    );
    expect(rooms.map((r) => r.title), ['첫 방', '방 2']);
    expect(rooms[0].rects, isEmpty);
    expect(rooms[1].rects.map((r) => r.surface), ['%3', '%4']);
    expect(rooms[1].rects[1].x, 50);
    expect(rooms[1].aspect, 1.75);
    expect(rooms[0].aspect, isNull);
    expect(rooms[1].paneOf('%3')?.status, 'waiting');
    expect(rooms[1].paneOf('%9'), isNull);
  });

  test('원격 기계 방도 배치가 실어 온 데스크톱 방 이름으로 선다', () {
    final layouts = [
      WindowLayout.fromJson({
        'idx': 0,
        'name': 'kasaterm',
        'cwd': '~/Desktop/kasaterm',
      }),
      WindowLayout.fromJson({'idx': 1, 'name': '', 'cwd': ''}),
      WindowLayout.fromJson({'idx': 2, 'name': 'notes'}),
    ];
    final rooms = HubModel.rooms(
      [pane('%1', 0), pane('%2', 1), pane('%3', 2)],
      const [],
      layouts,
    );
    expect(rooms.map((r) => r.title), [
      'kasaterm · ~/Desktop/kasaterm',
      '방 2',
      'notes',
    ]);
  });

  test('칸에도 탭에도 안 앉은 학생은 unplaced 로 따로 선다', () {
    final layouts = [
      WindowLayout.fromJson({
        'idx': 0,
        'panes': [
          {'surface_id': '%1', 'x': 0, 'y': 0, 'w': 50, 'h': 100},
          {
            'surface_id': '%2',
            'x': 50,
            'y': 0,
            'w': 50,
            'h': 100,
            'tabs': ['%2', '%3'],
            'tab_active': 1,
          },
        ],
      }),
    ];
    final room = HubModel.rooms(
      [pane('%1', 0), pane('%3', 0), pane('%4', 0, status: 'waiting')],
      const [],
      layouts,
    ).single;
    // 탭 목록에 실린 %3 은 자리가 있고, 아무 데도 없는 %4 만 남는다.
    expect(room.unplaced.map((p) => p.id), ['%4']);
    // 배치 자체가 없으면 지도도 없으니 줄도 없다.
    expect(HubModel.rooms([pane('%4', 0)], const []).single.unplaced, isEmpty);
  });

  test('닫아 둔(되살리기) pane 은 방에 안 들어간다', () {
    final closed = Pane(
      id: '%7',
      name: '쿠모',
      title: '',
      status: 'idle',
      window: 0,
      cwd: '/',
      closed: true,
    );
    final rooms = HubModel.rooms([pane('%1', 0), closed], const []);
    expect(rooms.single.panes.map((p) => p.id), ['%1']);
    expect(Pane.fromJson({'id': '%7', 'closed': true}).closed, isTrue);
    expect(Pane.fromJson({'id': '%7'}).closed, isFalse);
  });

  test('창 밖 셸은 첫 방에 안 섞이고 따로 선다', () {
    final web = Pane.fromJson({'id': 'web-1', 'cwd': '/tmp'});
    final busy = Pane.fromJson({
      'id': 'web-2',
      'harness': 'claude',
      'status': 'working',
    });
    final all = [pane('%1', 0), web, busy];
    expect(HubModel.rooms(all, const []).single.panes.map((p) => p.id), ['%1']);
    expect(HubModel.webShells(all).map((p) => p.id), ['web-2', 'web-1']);
  });

  test('서버가 배치를 안 주면 옛날과 같다', () {
    final rooms = HubModel.rooms([pane('%1', 0)], const []);
    expect(rooms.single.rects, isEmpty);
  });
}

void filterTests() {
  test('보기 설정 복사', () {
    const v = HubView(machine: '맥미니', fold: true);
    expect(v.copyWith(deviceRow: true).machine, '맥미니');
    expect(v.copyWith(machine: '').fold, isTrue);
  });

  test('메뉴는 고른 차례로 되살아나고, 나중에 생긴 메뉴는 기본대로 끝에 붙는다', () {
    expect(const HubMenu().shown, [HubMenuItem.find, HubMenuItem.bell, HubMenuItem.settings, HubMenuItem.newRoom, HubMenuItem.shape]);
    final menu = const HubMenu().show(HubMenuItem.bell, false).show(HubMenuItem.docs, true).move(3, 0);
    expect(menu.shown, [HubMenuItem.newRoom, HubMenuItem.find, HubMenuItem.settings, HubMenuItem.shape, HubMenuItem.docs]);
    expect(HubMenu.fromJson(menu.toJson()), menu);
    final old = HubMenu.fromJson({'order': ['newRoom', 'gone', 'find', 'find'], 'hidden': ['find']});
    expect(old.shown, [HubMenuItem.newRoom, HubMenuItem.bell, HubMenuItem.settings, HubMenuItem.shape]);
    expect(HubMenu.fromJson(null), const HubMenu());
  });

  test('방 높이는 위아래로 쌓인 줄 수를 따른다', () {
    PaneRect at(int x, int y, int w, int h) => PaneRect(surface: '%1', x: x, y: y, w: w, h: h);
    final one = roomMapHeight([at(0, 0, 100, 100)]);
    final beside = roomMapHeight([at(0, 0, 50, 100), at(50, 0, 50, 100)]);
    expect(one, lessThan(beside));
    expect(roomMapHeight([at(0, 0, 50, 100), at(50, 0, 50, 50), at(50, 50, 50, 50)]), beside * 2);
  });
}
