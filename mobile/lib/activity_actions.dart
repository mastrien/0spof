import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:open_filex/open_filex.dart';
import 'package:url_launcher/url_launcher.dart';

import 'models.dart';
import 'store.dart';
import 'theme.dart';

void _toast(BuildContext context, String msg) =>
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(msg)));

/// Abre um arquivo baixado no app padrão do Android (via FileProvider).
Future<void> openLocalFile(BuildContext context, String path) async {
  final r = await OpenFilex.open(path);
  if (r.type != ResultType.done && context.mounted) _toast(context, 'Não foi possível abrir: ${r.message}');
}

typedef LocalFileOpener = Future<void> Function(BuildContext context, String path);

const _directDownloadTypes = {
  'resource',
  'folder',
  'url',
  'page',
  'book',
  'quiz',
  'feedback',
  'questionnaire',
  'choice',
  'glossary',
  'wiki',
  'lesson',
};

final _scriptStyleRe = RegExp(r'<(script|style)\b[^>]*>[\s\S]*?</\1>', caseSensitive: false);
final _sourceSpaceRe = RegExp(r'[\r\n\t ]+');
final _blockBreakRe = RegExp(r'<br\s*/?>|</(?:p|div|li|tr|h[1-6]|blockquote|section|article)>', caseSensitive: false);
final _listItemRe = RegExp(r'<li\b[^>]*>', caseSensitive: false);
final _htmlTagRe = RegExp(r'<[^>]+>');
final _entityRe = RegExp(r'&(nbsp|amp|lt|gt|quot|#39|apos|mdash|ndash);');
final _horizSpaceRe = RegExp(r'[ \t]+');
final _multiBlankRe = RegExp(r'\n{3,}');

/// Converte HTML de descrições/avisos do Moodle em texto simples legível.
String stripHtmlToPlainText(String html) {
  if (html.trim().isEmpty) return '';
  var text = html
      .replaceAll(_scriptStyleRe, ' ')
      .replaceAll(_sourceSpaceRe, ' ')
      .replaceAll(_blockBreakRe, '\n')
      .replaceAll(_listItemRe, '• ')
      .replaceAll(_htmlTagRe, '');
  text = text.replaceAllMapped(
    _entityRe,
    (m) => switch (m[1]) {
      'nbsp' => ' ',
      'amp' => '&',
      'lt' => '<',
      'gt' => '>',
      'quot' => '"',
      '#39' || 'apos' => "'",
      'mdash' => '—',
      'ndash' => '–',
      _ => m[0]!,
    },
  );
  final lines = text.split('\n').map((l) => l.replaceAll(_horizSpaceRe, ' ').trim()).toList();
  return lines.join('\n').replaceAll(_multiBlankRe, '\n\n').trim();
}

/// Indica se o HTML da atividade referencia anexos hospedados no Moodle (`pluginfile.php`).
bool hasDownloadableAttachmentHint(String? description) =>
    (description ?? '').toLowerCase().contains('pluginfile.php');

/// Informa se a atividade suporta download manual no celular.
bool canDownloadActivity(
  String type, {
  String? description,
  required bool authenticated,
  bool hasLocalFiles = false,
}) {
  if (!authenticated) return false;
  if (_directDownloadTypes.contains(type)) return true;
  if (type == 'assign' || type == 'forum') {
    return hasDownloadableAttachmentHint(description) || hasLocalFiles;
  }
  return false;
}

/// Rótulo do botão de download manual para a atividade.
String downloadActionLabel(String type, {required bool hasLocalFiles}) {
  if (type == 'assign' || type == 'forum') {
    return hasLocalFiles ? 'Baixar anexos de novo' : 'Baixar anexo';
  }
  return hasLocalFiles ? 'Baixar de novo' : 'Baixar para o celular';
}

String _fileNameFromPath(String path) {
  for (final seg in path.split(RegExp(r'[\\/]')).reversed) {
    if (seg.trim().isNotEmpty) return seg.trim();
  }
  return path;
}

/// Junta `localPath` e `files` removendo caminhos duplicados, mantendo a ordem.
List<({String label, String path})> resolveActivityFiles({
  String? localPath,
  List<ActivityFile> files = const [],
}) {
  final result = <({String label, String path})>[];
  final seen = <String>{};
  for (final f in files) {
    if (f.localFilePath.isEmpty || !seen.add(f.localFilePath)) continue;
    final label = f.label.trim().isNotEmpty ? f.label.trim() : _fileNameFromPath(f.localFilePath);
    result.add((label: label, path: f.localFilePath));
  }
  if (localPath != null && localPath.isNotEmpty && seen.add(localPath)) {
    result.insert(0, (label: _fileNameFromPath(localPath), path: localPath));
  }
  return result;
}

/// Ações de uma atividade: ler descrição, abrir no Moodle, abrir/baixar material, enfileirar entrega.
Future<void> showActivityActions(
  BuildContext context,
  Store store, {
  required int id,
  required String title,
  required String type,
  String? url,
  String? localPath,
  String? description,
  List<ActivityFile> files = const [],
  LocalFileOpener openFile = openLocalFile,
}) {
  final resolvedFiles = resolveActivityFiles(localPath: localPath, files: files);
  final hasLocalFiles = resolvedFiles.isNotEmpty;
  final canDownload = canDownloadActivity(
    type,
    description: description,
    authenticated: store.session.authenticated,
    hasLocalFiles: hasLocalFiles,
  );
  final plainDescription = stripHtmlToPlainText(description ?? '');

  return showModalBottomSheet(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    builder: (sheet) {
      final p = Pal.of(sheet);
      final maxH = MediaQuery.sizeOf(sheet).height * 0.85;
      return SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: maxH),
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(20, 0, 20, 8),
                  child: Text(title, style: Theme.of(sheet).textTheme.titleMedium, maxLines: 3, overflow: TextOverflow.ellipsis),
                ),
                if (plainDescription.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                    child: Container(
                      padding: const EdgeInsets.all(12),
                      decoration: BoxDecoration(
                        color: p.softFill,
                        borderRadius: BorderRadius.circular(12),
                        border: Border.all(color: p.border),
                      ),
                      child: SelectableText(
                        plainDescription,
                        style: TextStyle(fontSize: 13.5, height: 1.4, color: p.ink),
                      ),
                    ),
                  ),
                for (final f in resolvedFiles)
                  ListTile(
                    leading: const Icon(Icons.file_open_outlined),
                    title: Text(
                      resolvedFiles.length == 1 ? 'Abrir material baixado' : f.label,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: resolvedFiles.length == 1 && f.label.isNotEmpty
                        ? Text(f.label, maxLines: 1, overflow: TextOverflow.ellipsis)
                        : null,
                    onTap: () {
                      Navigator.pop(sheet);
                      openFile(context, f.path);
                    },
                  ),
                if (canDownload)
                  ListTile(
                    leading: const Icon(Icons.download_outlined),
                    title: Text(downloadActionLabel(type, hasLocalFiles: hasLocalFiles)),
                    onTap: () {
                      Navigator.pop(sheet);
                      _download(context, store, id);
                    },
                  ),
                if (type == 'assign')
                  ListTile(
                    leading: const Icon(Icons.outbox_outlined),
                    title: const Text('Enfileirar entrega'),
                    subtitle: const Text('Hash SHA-256 + carimbo de tempo RFC 3161'),
                    onTap: () {
                      Navigator.pop(sheet);
                      pickAndEnqueue(context, store, id);
                    },
                  ),
                if (url != null)
                  ListTile(
                    leading: const Icon(Icons.open_in_browser),
                    title: const Text('Abrir no Moodle'),
                    onTap: () {
                      Navigator.pop(sheet);
                      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
                    },
                  ),
                const SizedBox(height: 8),
              ],
            ),
          ),
        ),
      );
    },
  );
}

Future<void> _download(BuildContext context, Store store, int id) async {
  _toast(context, 'Baixando…');
  try {
    final path = await store.downloadMedia(id);
    if (context.mounted) {
      ScaffoldMessenger.of(context).hideCurrentSnackBar();
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(
        content: const Text('Material salvo no celular.'),
        action: SnackBarAction(label: 'Abrir', onPressed: () => openLocalFile(context, path)),
      ));
    }
  } catch (e) {
    if (context.mounted) _toast(context, 'Falha no download: $e');
  }
}

/// Seletor de arquivo (injetável em testes): devolve o caminho escolhido ou nulo.
typedef FilePathPicker = Future<String?> Function();

Future<String?> pickFilePath() async {
  final picked = await FilePicker.pickFiles();
  return picked.isEmpty ? null : picked.first.path;
}

/// Escolhe um arquivo e o enfileira para a tarefa `assignId` (com carimbo RFC 3161 por padrão).
Future<void> pickAndEnqueue(BuildContext context, Store store, int assignId, {FilePathPicker pick = pickFilePath}) async {
  final path = await pick();
  if (path == null || !context.mounted) return;
  await enqueueFile(context, store, assignId, path);
}

/// Enfileira o arquivo já escolhido; com `fetchTsa` pede o carimbo RFC 3161.
Future<void> enqueueFile(BuildContext context, Store store, int assignId, String path, {bool fetchTsa = true}) async {
  _toast(context, fetchTsa ? 'Calculando hash e pedindo carimbo de tempo…' : 'Calculando hash…');
  try {
    final r = await store.enqueueSubmission(assignId, path, fetchTsa: fetchTsa);
    if (!context.mounted) return;
    ScaffoldMessenger.of(context).hideCurrentSnackBar();
    _toast(
      context,
      r.hasTsaToken
          ? 'Entrega #${r.outboxId} na fila, com carimbo RFC 3161.'
          : fetchTsa
              ? 'Entrega #${r.outboxId} na fila. Sem carimbo (TSA fora do ar): só o hash local foi registrado, sem prova de data.'
              : 'Entrega #${r.outboxId} na fila, sem carimbo de tempo.',
    );
  } catch (e) {
    if (context.mounted) {
      ScaffoldMessenger.of(context).hideCurrentSnackBar();
      _toast(context, 'Falha ao enfileirar: $e');
    }
  }
}

Future<void> showProof(BuildContext context, Store store, int outboxId) async {
  try {
    final p = await store.proof(outboxId);
    if (!context.mounted) return;
    await showDialog(
      context: context,
      builder: (d) => AlertDialog(
        title: Text('Comprovante · ${p.filename}', maxLines: 2, overflow: TextOverflow.ellipsis),
        content: SingleChildScrollView(
          child: SelectableText(p.report, style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
        ),
        actions: [
          TextButton(
            onPressed: () {
              Clipboard.setData(ClipboardData(text: p.report));
              Navigator.pop(d);
              _toast(context, 'Comprovante copiado.');
            },
            child: const Text('Copiar'),
          ),
          TextButton(onPressed: () => Navigator.pop(d), child: const Text('Fechar')),
        ],
      ),
    );
  } catch (e) {
    if (context.mounted) _toast(context, 'Erro ao gerar comprovante: $e');
  }
}
