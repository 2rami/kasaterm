import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/chat_pictures.dart';
import 'package:kasaterm_mobile/conversation.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=');

void main() {
  test('같은 자리는 한 번만 받고, 넘치면 오래 안 본 것부터 놓는다', () async {
    final asked = <int>[];
    final held = ChatPictures((p) async {
      asked.add(p.at);
      return Uint8List(ChatPictures.budget ~/ 2 - 1);
    });
    await held.of(const ChatPicture.at(1, 0));
    await held.of(const ChatPicture.at(2, 0));
    await held.of(const ChatPicture.at(1, 0));
    expect(asked, [1, 2]);
    await held.of(const ChatPicture.at(3, 0));
    await held.of(const ChatPicture.at(1, 0));
    expect(asked, [1, 2, 3], reason: '방금 본 1 은 남는다');
    await held.of(const ChatPicture.at(2, 0));
    expect(asked, [1, 2, 3, 2]);
  });

  testWidgets('못 받은 그림은 눌러서 다시 받는다', (tester) async {
    var fail = true;
    final held = ChatPictures((_) async => fail ? throw const FormatException('x') : _png);
    await tester.pumpWidget(MaterialApp(
      home: Center(
        child: ChatPictureView(picture: const ChatPicture.at(1, 0), pictures: held, label: '도구가 연 그림', height: 200),
      ),
    ));
    await tester.pump();
    expect(find.textContaining('눌러서 다시'), findsOneWidget);
    fail = false;
    await tester.tap(find.textContaining('눌러서 다시'));
    await tester.pump();
    await tester.pump();
    expect(find.byType(Image), findsOneWidget);
  });
}
