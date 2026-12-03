import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:spof_mobile_app/activity_actions.dart';
import 'package:spof_mobile_app/courses_pages.dart';
import 'package:spof_mobile_app/models.dart';

import 'helpers.dart';

void main() {
  group('stripHtmlToPlainText', () {
    test('remove scripts/estilos, preserva quebras e decodifica entidades', () {
      const html = '''
        <style>.x { color: red; }</style>
        <p>Leia o <strong>enunciado</strong> com atenção&nbsp;&amp;&nbsp;entregue:</p>
        <ul>
          <li>Arquivo &quot;principal&quot; em PDF</li>
          <li>Anexo &lt;extra&gt; &#39;opcional&#39;</li>
        </ul>
        <script>alert('xss')</script>
        <p>Prazo final &mdash; 23:59</p>
      ''';
      expect(
        stripHtmlToPlainText(html),
        'Leia o enunciado com atenção & entregue:\n'
        '• Arquivo "principal" em PDF\n'
        '• Anexo <extra> \'opcional\'\n'
        'Prazo final — 23:59',
      );
    });

    test('retorna vazio para HTML sem texto visível', () {
      expect(stripHtmlToPlainText('  <div><br/></div>  '), isEmpty);
      expect(stripHtmlToPlainText(''), isEmpty);
    });
  });

  group('canDownloadActivity e rótulo', () {
    test('exige sessão autenticada', () {
      expect(
        canDownloadActivity(
          'assign',
          description: '<a href="https://moodle/pluginfile.php/1/a.pdf">A</a>',
          authenticated: false,
        ),
        isFalse,
      );
    });

    test('libera assign e forum apenas quando há pluginfile.php ou arquivo local', () {
      expect(
        canDownloadActivity(
          'assign',
          description: '<p>Veja <a href="https://moodle/PLUGINFILE.PHP/1/enunciado.pdf">PDF</a></p>',
          authenticated: true,
        ),
        isTrue,
      );
      expect(
        canDownloadActivity(
          'forum',
          description: '<p>Aviso sem anexo externo</p>',
          authenticated: true,
        ),
        isFalse,
      );
      expect(
        canDownloadActivity(
          'forum',
          description: '<p>Aviso sem anexo novo</p>',
          authenticated: true,
          hasLocalFiles: true,
        ),
        isTrue,
      );
      expect(downloadActionLabel('assign', hasLocalFiles: false), 'Baixar anexo');
      expect(downloadActionLabel('forum', hasLocalFiles: true), 'Baixar anexos de novo');
    });

    test('libera tipos de conteúdo direto e usa rótulo padrão', () {
      for (final type in ['resource', 'folder', 'page', 'book', 'quiz']) {
        expect(canDownloadActivity(type, authenticated: true), isTrue);
      }
      expect(downloadActionLabel('resource', hasLocalFiles: false), 'Baixar para o celular');
      expect(downloadActionLabel('page', hasLocalFiles: true), 'Baixar de novo');
    });
  });

  group('Activity.fromJson', () {
    test('faz parse de files quando presente e usa lista vazia quando omitido', () {
      final withFiles = Activity.fromJson(actJson(
        10,
        'Pasta da Semana',
        'folder',
        files: [
          {
            'id': 1,
            'label': 'Slide 01.pdf',
            'source_url': 'https://moodle/pluginfile.php/1/slide01.pdf',
            'local_file_path': '/tmp/slide01.pdf',
            'content_mime': 'application/pdf',
          },
          {
            'id': 2,
            'label': 'Roteiro.docx',
            'source_url': null,
            'local_file_path': '/tmp/roteiro.docx',
            'content_mime': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
          },
        ],
      ));
      expect(withFiles.files, hasLength(2));
      expect(withFiles.files[0].label, 'Slide 01.pdf');
      expect(withFiles.files[1].localFilePath, '/tmp/roteiro.docx');

      final rawWithoutFiles = Map<String, dynamic>.from(actJson(11, 'Simples', 'resource'))..remove('files');
      final withoutFiles = Activity.fromJson(rawWithoutFiles);
      expect(withoutFiles.files, isEmpty);
    });
  });

  group('showActivityActions', () {
    testWidgets('assign com descrição e pluginfile.php exibe texto e botão Baixar anexo', (tester) async {
      tester.view.physicalSize = const Size(800, 1600);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);

      final store = FakeStore()
        ..session = SessionInfo.fromJson({'is_authenticated': true, 'base_url': 'https://moodle.example'});

      await tester.pumpWidget(app(Scaffold(
        body: Builder(
          builder: (c) => TextButton(
            onPressed: () => showActivityActions(
              c,
              store,
              id: 42,
              title: 'Trabalho 1',
              type: 'assign',
              description: '<p>Entregar em PDF.<br>Anexo: <a href="https://moodle.example/pluginfile.php/9/enunciado.pdf">Enunciado</a></p>',
            ),
            child: const Text('abrir'),
          ),
        ),
      )));

      await tester.tap(find.text('abrir'));
      await tester.pumpAndSettle();

      expect(find.textContaining('Entregar em PDF.'), findsOneWidget);
      expect(find.text('Baixar anexo'), findsOneWidget);

      await tester.tap(find.text('Baixar anexo'));
      await tester.pumpAndSettle();
      expect(store.downloadedIds, [42]);
    });

    testWidgets('forum com pluginfile.php exibe mensagens e Baixar anexo; assign sem anexo oculta download', (tester) async {
      tester.view.physicalSize = const Size(800, 1600);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);

      final store = FakeStore()
        ..session = SessionInfo.fromJson({'is_authenticated': true, 'base_url': 'https://moodle.example'});

      await tester.pumpWidget(app(Scaffold(
        body: Column(
          children: [
            Builder(
              builder: (c) => TextButton(
                onPressed: () => showActivityActions(
                  c,
                  store,
                  id: 7,
                  title: 'Quadro de Avisos',
                  type: 'forum',
                  description: '<p>Prova adiada para sexta.<a href="https://moodle.example/pluginfile.php/12/cronograma.pdf">Cronograma</a></p>',
                ),
                child: const Text('forum'),
              ),
            ),
            Builder(
              builder: (c) => TextButton(
                onPressed: () => showActivityActions(
                  c,
                  store,
                  id: 8,
                  title: 'Resumo Sem Anexo',
                  type: 'assign',
                  description: '<p>Escreva 20 linhas diretamente no texto.</p>',
                ),
                child: const Text('assign'),
              ),
            ),
          ],
        ),
      )));

      await tester.tap(find.text('forum'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Prova adiada para sexta.'), findsOneWidget);
      expect(find.text('Baixar anexo'), findsOneWidget);

      // Fecha a folha tocando fora (no scrim) e abre a tarefa sem pluginfile.php.
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();

      await tester.tap(find.text('assign'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Escreva 20 linhas diretamente no texto.'), findsOneWidget);
      expect(find.text('Baixar anexo'), findsNothing);
    });

    testWidgets('lista múltiplos arquivos locais e abre cada um pelo opener do sistema', (tester) async {
      tester.view.physicalSize = const Size(800, 1600);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);

      final store = FakeStore();
      final openedPaths = <String>[];
      final files = [
        ActivityFile.fromJson({
          'id': 1,
          'label': 'Guia de Estudos.pdf',
          'source_url': null,
          'local_file_path': '/storage/guia.pdf',
          'content_mime': 'application/pdf',
        }),
        ActivityFile.fromJson({
          'id': 2,
          'label': 'Planilha de Notas.xlsx',
          'source_url': null,
          'local_file_path': '/storage/notas.xlsx',
          'content_mime': 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        }),
      ];

      await tester.pumpWidget(app(Scaffold(
        body: Builder(
          builder: (c) => TextButton(
            onPressed: () => showActivityActions(
              c,
              store,
              id: 55,
              title: 'Pasta de Materiais',
              type: 'folder',
              files: files,
              openFile: (_, path) async => openedPaths.add(path),
            ),
            child: const Text('abrir_multi'),
          ),
        ),
      )));

      await tester.tap(find.text('abrir_multi'));
      await tester.pumpAndSettle();

      expect(find.text('Guia de Estudos.pdf'), findsOneWidget);
      expect(find.text('Planilha de Notas.xlsx'), findsOneWidget);

      await tester.tap(find.text('Planilha de Notas.xlsx'));
      await tester.pumpAndSettle();
      expect(openedPaths, ['/storage/notas.xlsx']);
    });
  });

  group('CourseDetailPage descrições e múltiplos arquivos', () {
    testWidgets('mostra resumo da seção, chip Offline para label e abre descrição no toque', (tester) async {
      tester.view.physicalSize = const Size(800, 2000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);

      final store = FakeStore()
        ..session = SessionInfo.fromJson({'is_authenticated': true, 'base_url': 'https://moodle.example'})
        ..sections = [
          sectionOf(
            1,
            'Semana 1',
            [
              actJson(1, 'Recado do Professor', 'label', description: '<p>Tragam notebook na quinta.</p>'),
              actJson(
                2,
                'Entrega Projeto',
                'assign',
                due: farFuture,
                description: '<p>Subam o código <a href="https://moodle.example/pluginfile.php/3/edital.pdf">Edital</a></p>',
              ),
            ],
            summary: '<p>Leitura introdutória desta semana.</p>',
          ),
        ];

      await tester.pumpWidget(app(CourseDetailPage(store: store, course: course(1))));
      await tester.pumpAndSettle();

      expect(find.text('Leitura introdutória desta semana.'), findsOneWidget);
      expect(find.text('TXT'), findsOneWidget);
      expect(find.text('Offline'), findsOneWidget);

      await tester.tap(find.text('Entrega Projeto').last);
      await tester.pumpAndSettle();
      expect(find.textContaining('Subam o código'), findsOneWidget);
      expect(find.text('Baixar anexo'), findsOneWidget);
    });
  });
}
