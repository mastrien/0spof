// HTML offline simulado, compartilhado pelos testes jsdom e Chromium.
const hostile = `<!doctype html><html><head><title>Livro hostil</title>
<meta http-equiv="refresh" content="0;url=https://evil.test/"><base href="https://evil.test/">
<script>window.__pwned=1</script></head><body>
<h1>Capítulo 1</h1>
<script>window.__pwned=2</script>
<img src="https://moodle.test/p.png" onerror="window.__pwned=3" alt="ok">
<img src=x onerror="window.__pwned=4">
<svg onload="window.__pwned=5"><circle r="5"/></svg>
<a href="javascript:window.__pwned=6">clique</a>
<a href="https://moodle.test/ok">link seguro</a>
<iframe srcdoc="<script>parent.__pwned=7</script>"></iframe>
<form action="https://evil.test/"><input name="q"><button>enviar</button></form>
<div onclick="window.__pwned=8" style="background:url(javascript:1)">div</div>
<object data="javascript:1"></object><embed src="javascript:1">
<p>fim</p></body></html>`;
const legit = `<!doctype html><html><head><meta charset="utf-8"><title>Livro de Redes</title></head><body>
<h1>Redes de computadores</h1><h2>Camadas</h2>
<p>Texto com <strong>negrito</strong>, <em>itálico</em> e <a href="https://moodle.test/ok">link</a>.</p>
<ul><li>Aplicação</li><li>Transporte</li></ul><ol><li>um</li><li>dois</li></ol>
<img src="img/diagrama.png" alt="Diagrama relativo" width="3000" height="1500">
<img src="https://moodle.test/p.png" alt="Remota" width="3000" style="width:3000px">
<table><thead><tr><th>Camada</th><th>PDU</th></tr></thead><tbody><tr><td>Rede</td><td>Pacote</td></tr></tbody></table>
<pre>${"linha de código bem longa sem quebra ".repeat(20)}</pre></body></html>`;
module.exports = { OFFLINE_PAGE: { hostile, legit } };
