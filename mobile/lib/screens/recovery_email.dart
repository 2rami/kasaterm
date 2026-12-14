import 'dart:async';

import 'package:flutter/material.dart';

import '../look.dart';
import '../relay_account.dart';
import 'controls.dart';

Future<bool?> showRecoveryEmailSheet(
  BuildContext context, {
  required AccountProfile profile,
  required RelayAccountApi Function() api,
}) => showModalBottomSheet<bool>(
  context: context,
  isScrollControlled: true,
  showDragHandle: true,
  builder: (_) => ModalLook(child: _RecoveryEmailSheet(profile, api)),
);

class _RecoveryEmailSheet extends StatefulWidget {
  const _RecoveryEmailSheet(this.profile, this.api);

  final AccountProfile profile;
  final RelayAccountApi Function() api;

  @override
  State<_RecoveryEmailSheet> createState() => _RecoveryEmailSheetState();
}

class _RecoveryEmailSheetState extends State<_RecoveryEmailSheet> {
  late final _email = TextEditingController(text: widget.profile.recoveryEmail);
  final _password = TextEditingController();
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _email.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    if (_busy) return;
    if (_email.text.trim().isEmpty || _password.text.isEmpty) {
      setState(() => _error = '복구 이메일과 지금 비밀번호를 입력해 주세요.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    final api = widget.api();
    try {
      await api.requestRecoveryEmail(_email.text, _password.text);
      if (mounted) Navigator.of(context).pop(true);
    } on AccountException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } finally {
      api.close();
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SafeArea(
      child: SingleChildScrollView(
        padding: EdgeInsets.fromLTRB(
          Look.pagePad,
          0,
          Look.pagePad,
          Look.pagePad + MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('복구 이메일', style: theme.textTheme.titleLarge),
            const SizedBox(height: Look.groupGap),
            const Text('메일에서 주소를 확인하면 비밀번호 재설정에 쓸 수 있어요.'),
            const SizedBox(height: Look.groupGap),
            LabeledField(
              label: '복구 이메일 주소',
              child: TextField(
                controller: _email,
                enabled: !_busy,
                keyboardType: TextInputType.emailAddress,
                autocorrect: false,
                autofillHints: const [AutofillHints.email],
              ),
            ),
            const SizedBox(height: Look.groupGap),
            LabeledField(
              label: '지금 비밀번호',
              child: TextField(
                controller: _password,
                enabled: !_busy,
                obscureText: true,
                autocorrect: false,
                enableSuggestions: false,
              ),
            ),
            if (_error case final error?) ...[
              const SizedBox(height: Look.groupGap),
              Text(error, style: TextStyle(color: theme.colorScheme.error)),
            ],
            const SizedBox(height: Look.groupGap),
            FilledButton(
              onPressed: _busy ? null : () => unawaited(_send()),
              child: Text(_busy ? '보내는 중…' : '확인 링크 보내기'),
            ),
          ],
        ),
      ),
    );
  }
}
