import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

class LegalLinks extends StatelessWidget {
  const LegalLinks({super.key});

  Future<void> _open(BuildContext context, String path) async {
    final uri = Uri.https('kasa.page', path);
    if (!await launchUrl(uri, mode: LaunchMode.externalApplication) &&
        context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('브라우저에서 문서를 열 수 없어요.')),
      );
    }
  }

  @override
  Widget build(BuildContext context) => Wrap(
    alignment: WrapAlignment.center,
    spacing: 8,
    children: [
      TextButton(
        onPressed: () => _open(context, '/terms/'),
        child: const Text('이용약관'),
      ),
      TextButton(
        onPressed: () => _open(context, '/privacy/'),
        child: const Text('개인정보처리방침'),
      ),
    ],
  );
}
