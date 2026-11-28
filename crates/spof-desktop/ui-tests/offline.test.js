// Node + jsdom:  NODE_PATH=<pasta com jsdom> node --test crates/spof-desktop/ui-tests/offline.test.js
// Decisão view/open/unsupported (paridade com o Rust via offline-fixtures.json) e
// sanitização do HTML offline com os payloads XSS.
const test = require("node:test");
const assert = require("node:assert");
const { JSDOM } = require("jsdom");
const { sanitizeMoodleHtml } = require("../ui/sanitize.js");
const { classifyLocalFile, fileName } = require("../ui/offline-caps.js");
const fx = require("./offline-fixtures.json");
const { XSS } = require("./sanitize-cases.js");
const { OFFLINE_PAGE } = require("./offline-page.js");

const win = new JSDOM("").window;
const san = (h, extra) => sanitizeMoodleHtml(h, Object.assign({ DOMParser: win.DOMParser }, extra));

test("classifyLocalFile bate com as fixtures compartilhadas com o Rust", () => {
  for (const [path, want] of fx.cases) {
    assert.strictEqual(classifyLocalFile(path, fx.caps), want, JSON.stringify(path));
  }
});

test("sem capabilities (backend antigo) mantém o comportamento anterior: open", () => {
  assert.strictEqual(classifyLocalFile("a.bin", null), "open");
  assert.strictEqual(classifyLocalFile("a.bin", {}), "open");
});

test("html/svg nunca são 'open'; img/bin nunca são 'view' nem 'open'", () => {
  for (const e of ["html", "htm", "svg"]) assert.ok(!fx.caps.open_extensions.includes(e));
  for (const e of ["img", "bin"]) {
    assert.ok(!fx.caps.open_extensions.includes(e) && !fx.caps.view_extensions.includes(e));
  }
  assert.strictEqual(fileName("C:\\a\\b\\c.html"), "c.html");
});

test("HTML offline hostil: nada executável sobrevive", () => {
  const out = san(OFFLINE_PAGE.hostile, { keepAltOfDroppedImages: true });
  const doc = new win.DOMParser().parseFromString("<!doctype html><body>" + out, "text/html");
  assert.strictEqual(doc.querySelectorAll("script,iframe,form,input,button,base,meta,object,embed,svg,style,link").length, 0, out);
  for (const el of doc.body.querySelectorAll("*")) {
    for (const a of el.attributes) {
      assert.ok(!/^on/i.test(a.name) && a.name !== "srcdoc" && a.name !== "formaction", a.name);
      if (a.name === "href") assert.match(a.value, /^https?:\/\//);
      if (a.name === "src") assert.match(a.value, /^(https?:\/\/|data:image\/(png|jpe?g|gif|webp|bmp|avif);base64,)/);
    }
  }
  assert.doesNotMatch(out, /javascript:|alert\(|srcdoc|http-equiv|refresh|onerror|onload/i);
});

test("HTML legítimo mantém estrutura; imagem relativa vira texto alternativo", () => {
  const out = san(OFFLINE_PAGE.legit, { keepAltOfDroppedImages: true });
  const doc = new win.DOMParser().parseFromString("<!doctype html><body>" + out, "text/html");
  for (const sel of ["h1", "h2", "ul li", "ol li", "table th", "table td", "pre", "a[href^='https://']", "img[src^='https://']"]) {
    assert.ok(doc.querySelector(sel), "faltou " + sel);
  }
  assert.ok(doc.querySelector("em") && /\[Diagrama relativo\]/.test(out), out);
  assert.strictEqual(doc.querySelectorAll("img[src='img/diagrama.png']").length, 0);
});

test("sem a opção, imagem relativa continua sendo removida (sec.summary inalterado)", () => {
  assert.strictEqual(san('<p>a<img src="x.png" alt="Alt">b</p>'), "<p>ab</p>");
  assert.strictEqual(san('<p>a<img src="x.png" alt="Alt">b</p>', { keepAltOfDroppedImages: true }), "<p>a<em>[Alt]</em>b</p>");
  assert.strictEqual(san('<img src="x.png" alt="<script>alert(1)</script>">', { keepAltOfDroppedImages: true }), "<em>[&lt;script&gt;alert(1)&lt;/script&gt;]</em>");
});

test("a opção não vaza entre chamadas", () => {
  san('<img src="x.png" alt="A">', { keepAltOfDroppedImages: true });
  assert.strictEqual(san('<img src="x.png" alt="A">'), "");
});

test("payloads XSS do corpus continuam seguros com a opção ligada", () => {
  for (const [name, html] of XSS) {
    const out = san(html, { keepAltOfDroppedImages: true });
    const doc = new win.DOMParser().parseFromString("<!doctype html><body>" + out, "text/html");
    assert.strictEqual(doc.querySelectorAll("script,iframe,form,svg,object,embed,style,base").length, 0, name);
    for (const el of doc.body.querySelectorAll("*")) {
      for (const a of el.attributes) {
        assert.ok(!/^on/i.test(a.name) && a.name !== "srcdoc", name + ": " + a.name);
        if (a.name === "href") assert.match(a.value, /^https?:\/\//i, name);
      }
    }
  }
});
