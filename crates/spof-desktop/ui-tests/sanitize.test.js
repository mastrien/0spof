// Roda em Node sem navegador:  NODE_PATH=<pasta com jsdom> node --test crates/spof-desktop/ui-tests/sanitize.test.js
const test = require("node:test");
const assert = require("node:assert");
const { JSDOM } = require("jsdom");
const { sanitizeMoodleHtml } = require("../ui/sanitize.js");
const { XSS, LEGIT } = require("./sanitize-cases.js");

const win = new JSDOM("").window;
const opts = { DOMParser: win.DOMParser };
const san = (h) => sanitizeMoodleHtml(h, opts);

const ALLOWED = new Set("a abbr b blockquote br caption cite code col colgroup dd del details div dl dt em figcaption figure h1 h2 h3 h4 h5 h6 hr i img ins kbd li mark ol p pre q s samp small span strong sub summary sup table tbody td tfoot th thead tr u ul var".split(" "));

// Reparseia a saída e confere que só há o que a allowlist permite.
function assertStructurallySafe(out) {
  const doc = new win.DOMParser().parseFromString("<!doctype html><body>" + out, "text/html");
  doc.body.querySelectorAll("*").forEach((el) => {
    assert.ok(ALLOWED.has(el.localName), "tag fora da allowlist: " + el.localName);
    for (const a of el.attributes) {
      assert.ok(!/^on/i.test(a.name), "atributo on*: " + a.name);
      assert.ok(!["srcdoc", "formaction", "id", "class", "name"].includes(a.name), "atributo proibido: " + a.name);
      if (a.name === "href") assert.match(a.value, /^https?:\/\//i);
      if (a.name === "src") assert.match(a.value, /^(https?:\/\/|data:image\/(png|jpe?g|gif|webp|bmp|avif);base64,)/i);
      if (a.name === "style") assert.doesNotMatch(a.value, /url|expression|javascript|\\/i);
    }
    if (el.localName === "a") {
      assert.strictEqual(el.getAttribute("target"), "_blank");
      assert.strictEqual(el.getAttribute("rel"), "noopener noreferrer");
    }
  });
  // idempotência: reparsear e sanear de novo não muda nada (sem mXSS)
  assert.strictEqual(san(out), out, "saída não é estável sob reparse");
}

for (const [name, input, forbid, keep] of XSS) {
  test("xss: " + name, () => {
    const out = san(input);
    for (const re of forbid) assert.doesNotMatch(out, re, "saída: " + out.slice(0, 300));
    for (const re of keep) assert.match(out, re, "saída: " + out.slice(0, 300));
    assertStructurallySafe(out);
  });
}

for (const [name, input, keep] of LEGIT) {
  test("legítimo: " + name, () => {
    const out = san(input);
    for (const re of keep) assert.match(out, re, "saída: " + out);
    assertStructurallySafe(out);
  });
}

test("entradas não-string", () => {
  assert.strictEqual(san(null), "");
  assert.strictEqual(san(undefined), "");
  assert.strictEqual(san(42), "42");
});

test("sem DOMParser falha fechado (texto escapado)", () => {
  const saved = global.DOMParser;
  assert.strictEqual(sanitizeMoodleHtml("<img src=x onerror=1>"), "&lt;img src=x onerror=1&gt;");
  global.DOMParser = saved;
});
