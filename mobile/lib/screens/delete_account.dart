import 'dart:async';

import 'package:flutter/material.dart';

import '../look.dart';
import '../relay_account.dart';
import 'controls.dart';

typedef SubmitAccountDeletion =
    Future<AccountDeletionStatus> Function(String receipt, String? password);

Future<AccountDeletionStatus?> showDeleteAccountSheet(
  BuildContext context, {
  required AccountProfile profile,
  required SubmitAccountDeletion submit,
}) => showModalBottomSheet<AccountDeletionStatus>(
  context: context,
  isScrollControlled: true,
  isDismissible: false,
  enableDrag: false,
  builder: (_) => ModalLook(child: _DeleteAccountSheet(profile, submit)),
);

class _DeleteAccountSheet extends StatefulWidget {
  const _DeleteAccountSheet(this.profile, this.submit);

  final AccountProfile profile;
  final SubmitAccountDeletion submit;

  @override
  State<_DeleteAccountSheet> createState() => _DeleteAccountSheetState();
}

class _DeleteAccountSheetState extends State<_DeleteAccountSheet> {
  final _password = TextEditingController();
  late final _receipt = newDeletionReceipt();
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  Future<void> _confirm() async {
    if (_busy) return;
    if (widget.profile.hasPassword && _password.text.isEmpty) {
      setState(() => _error = '지금 비밀번호를 입력해 주세요.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final result = await widget.submit(
        _receipt,
        widget.profile.hasPassword ? _password.text : null,
      );
      if (mounted) Navigator.of(context).pop(result);
    } on AccountException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return PopScope(
      canPop: !_busy,
      child: SafeArea(
        child: SingleChildScrollView(
          padding: EdgeInsets.fromLTRB(
            Look.pagePad,
            Look.pagePad,
            Look.pagePad,
            Look.pagePad + MediaQuery.viewInsetsOf(context).bottom,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('KASA 계정 삭제', style: theme.textTheme.titleLarge),
              const SizedBox(height: Look.groupGap),
              const Text(
                '모든 기기에서 로그아웃돼요. 프로필과 연결된 로그인, 서버에 동기화한 데이터를 영구 삭제해요.',
              ),
              if (widget.profile.hasPassword) ...[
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
              ],
              if (_error case final error?) ...[
                const SizedBox(height: Look.groupGap),
                Text(error, style: TextStyle(color: scheme.error)),
              ],
              const SizedBox(height: Look.groupGap),
              FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor: scheme.error,
                  foregroundColor: scheme.onError,
                ),
                onPressed: _busy ? null : () => unawaited(_confirm()),
                child: Text(_busy ? '삭제 요청 처리 중…' : '계정 삭제'),
              ),
              TextButton(
                onPressed: _busy ? null : () => Navigator.of(context).pop(),
                child: const Text('취소'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
