import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'attachments.dart';
import 'image_attachment.dart';
import 'server.dart';

class PhotoAttachmentButton extends StatefulWidget {
  const PhotoAttachmentButton({
    super.key,
    required this.server,
    required this.pane,
    required this.enabled,
    this.onBusy,
    this.onAttached,
    this.confirm = true,
    this.disabledReason,
    this.pickImage = pickAttachmentImage,
    this.pickFiles,
    this.onFiles,
  });

  final Server server;
  final Pane pane;
  final bool enabled;

  /// 꺼져 있을 때 눌렀을 때 띄울 이유. 없으면 아무 반응 없이 회색 — 왜 안 눌리는지
  /// 모르게 된다(2026-09-17 지적 「사진첨부 버튼 왜 안 눌리냐」).
  final String? disabledReason;
  final ValueChanged<bool>? onBusy;

  /// 붙인 사진 — 서버가 받은 그 바이트.
  final ValueChanged<Uint8List>? onAttached;

  /// 붙였다는 알림 띠. 붙인 사진을 화면이 따로 보여 주면 끈다.
  final bool confirm;
  final Future<Uint8List?> Function() pickImage;

  /// 있으면 누를 때 사진·파일을 고른다. 고른 파일은 [onFiles] 가 붙인다(그 기계에 두고 경로를 상자에).
  final Future<List<LocalFile>> Function()? pickFiles;
  final Future<void> Function(List<LocalFile>)? onFiles;

  @override
  State<PhotoAttachmentButton> createState() => _PhotoAttachmentButtonState();
}

class _PhotoAttachmentButtonState extends State<PhotoAttachmentButton> {
  bool _busy = false;
  bool _uploading = false;

  Future<void> _attach() async {
    if (_busy || !widget.enabled) return;
    // A navigation/focus change while the picker is open must not redirect an
    // image to the newly selected student or another authenticated server.
    final server = widget.server;
    final pane = widget.pane;
    setState(() => _busy = true);
    widget.onBusy?.call(true);
    try {
      final bytes = await widget.pickImage();
      if (bytes == null || !mounted) return;
      if (widget.pane.id != pane.id ||
          widget.pane.machine != pane.machine ||
          widget.server != server ||
          !(ModalRoute.of(context)?.isCurrent ?? true)) {
        return;
      }
      if (!widget.enabled) {
        _message('연결이 끊겨 사진을 보내지 않았어요. 다시 연결되면 첨부해 주세요.');
        return;
      }
      setState(() => _uploading = true);
      await server.pasteImage(pane.id, bytes, machine: pane.machine);
      if (!mounted) return;
      widget.onAttached?.call(bytes);
      if (widget.confirm) {
        _message('사진을 입력창에 첨부했어요. 보내기를 누르면 함께 전달돼요.');
      }
    } on ServerException catch (error) {
      if (mounted) _message(error.message);
    } catch (_) {
      if (mounted) _message('사진을 불러오지 못했어요. 사진 접근 권한이나 파일을 확인해 주세요.');
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _uploading = false;
        });
        widget.onBusy?.call(false);
      }
    }
  }

  Future<void> _choose() async {
    final pick = await showModalBottomSheet<int>(
      context: context,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListTile(
              leading: const Icon(Icons.photo_library_outlined),
              title: const Text('사진'),
              onTap: () => Navigator.pop(context, 0),
            ),
            ListTile(
              leading: const Icon(Icons.insert_drive_file_outlined),
              title: const Text('파일'),
              onTap: () => Navigator.pop(context, 1),
            ),
          ],
        ),
      ),
    );
    if (!mounted) return;
    if (pick == 0) await _attach();
    if (pick == 1) await _attachFiles();
  }

  Future<void> _attachFiles() async {
    final pick = widget.pickFiles;
    final attach = widget.onFiles;
    if (_busy || !widget.enabled || pick == null || attach == null) return;
    final server = widget.server;
    final pane = widget.pane;
    setState(() => _busy = true);
    widget.onBusy?.call(true);
    try {
      final files = await pick();
      if (files.isEmpty || !mounted) return;
      if (widget.pane.id != pane.id || widget.pane.machine != pane.machine || widget.server != server) return;
      setState(() => _uploading = true);
      await attach(files);
    } catch (_) {
      if (mounted) _message('파일을 불러오지 못했어요. 다시 골라 주세요.');
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _uploading = false;
        });
        widget.onBusy?.call(false);
      }
    }
  }

  void _message(String message) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(message)));
  }

  @override
  Widget build(BuildContext context) {
    final reason = widget.disabledReason;
    final off = !widget.enabled && reason != null;
    final both = widget.pickFiles != null && widget.onFiles != null;
    return IconButton(
      tooltip: switch ((_busy, _uploading, both)) {
        (true, true, true) => '첨부 중',
        (true, true, false) => '사진 첨부 중',
        (true, false, true) => '고르는 중',
        (true, false, false) => '사진 선택 중',
        (false, _, true) => '첨부',
        (false, _, false) => '사진 첨부',
      },
      onPressed: _busy
          ? null
          : widget.enabled
          ? (both ? _choose : _attach)
          : off
          ? () => _message(reason)
          : null,
      // 꺼진 모양은 그대로 — 눌러서 이유를 들을 수 있을 뿐 켜진 것처럼 보이면 안 된다.
      color: off ? Theme.of(context).disabledColor : null,
      icon: _busy
          ? const SizedBox(
              width: 18,
              height: 18,
              child: CircularProgressIndicator(strokeWidth: 2),
            )
          : Icon(both ? Icons.attach_file : Icons.add_photo_alternate_outlined, size: 22),
    );
  }
}
