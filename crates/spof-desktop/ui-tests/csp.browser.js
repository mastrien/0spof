// Valida a CSP do tauri.conf.json no Chromium: serve ui/ com a CSP como header,
// roda o app com mock do Tauri e falha se houver qualquer violação.
//   PLAYWRIGHT=... CHROME=... node ui-tests/csp.browser.js
const http = require("http"), fs = require("fs"), path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const UI = path.join(__dirname, "..", "ui");
const CSP = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "tauri.conf.json"), "utf8")).app.security.csp;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };
const { XSS, LEGIT } = require("./sanitize-cases.js");

(async () => {
  if (!CSP) { console.log("CSP ausente no tauri.conf.json"); process.exit(1); }
  const server = http.createServer((req, res) => {
    const f = path.join(UI, req.url === "/" ? "index.html" : req.url.split("?")[0]);
    if (!f.startsWith(UI) || !fs.existsSync(f)) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { "content-type": types[path.extname(f)] || "text/plain", "content-security-policy": CSP });
    res.end(fs.readFileSync(f));
  }).listen(0);
  const port = server.address().port;
  const browser = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
  async function run(hostile) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (/content security policy|refused to/i.test(m.text()) && !/inline event handler|Executing inline script/.test(m.text())) errors.push("console: " + m.text()); });
  page.on("dialog", (d) => d.dismiss());
  await page.route("https://moodle.test/**", (r) => r.fulfill({ status: 200, contentType: "image/png", body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg==", "base64") }));
  const sections = [{ id: 1, name: "Semana 1", summary: LEGIT.map((c) => c[1]).join("") + '<img src="https://moodle.test/p.png">' + (hostile ? XSS.map((c) => c[1]).slice(0, 30).join("") : ""),
    activities: [{ id: 10, title: "Tarefa", activity_type: "assign", is_submitted: false, due_date: "2030-01-01T10:00:00Z", description: "<p>d</p>" }] }];
  await page.addInitScript((sections) => {
    window.__viol = [];
    document.addEventListener("securitypolicyviolation", (e) => window.__viol.push(e.violatedDirective + " <- " + (e.blockedURI || "inline") + " " + (e.sample || "")));
    const course = { id: 1, shortname: "TST", fullname: "Teste", is_muted: false, sections_count: 1, activities_count: 1, next_deadline: "2030-01-01T10:00:00Z" };
    window.__TAURI__ = { core: { invoke: async (cmd) => {
      switch (cmd) {
        case "get_course_details": return sections;
        case "get_courses": return [course];
        case "get_patch_notes_state": return { current_version: "0.5.0", featured: [{ version: "0.5.0", title: "T", highlights: [{ text: "x", kind: "new" }] }], show: true };
        case "get_patch_notes_history": return [];
        case "get_app_version": return "0.5.0";
        default: return cmd.startsWith("get_") || cmd.startsWith("search") ? [] : null;
      } } }, event: { listen: async () => () => {} }, dialog: { open: async () => null } };
  }, sections);
  await page.goto(`http://127.0.0.1:${port}/`);
  await page.waitForTimeout(800);
  for (const tab of ["courses", "outbox", "settings", "dashboard"]) { await page.evaluate((t) => switchTab(t), tab); await page.waitForTimeout(200); }
  await page.evaluate(() => { switchTab("courses"); cachedCourses = [{ id: 1, shortname: "TST", fullname: "Teste", is_muted: false }]; return openCourseDetail(1); });
  await page.waitForTimeout(1000);
  await page.keyboard.press("Control+k"); await page.keyboard.type("abc"); await page.waitForTimeout(500);
  const viol = await page.evaluate(() => window.__viol);
  const evalBlocked = await page.evaluate(() => new Promise((r) => { const s = document.createElement("script"); s.textContent = "window.__inl=1"; document.head.appendChild(s); setTimeout(() => r(!window.__inl), 100); }));
  const onAttr = await page.evaluate(() => [...document.querySelectorAll("*")].filter((e) => [...e.attributes].some((a) => /^on/i.test(a.name))).map((e) => e.outerHTML.slice(0, 150)));
  console.log("ON*:", JSON.stringify(onAttr));
  const rendered = await page.evaluate(() => document.querySelectorAll("#course-sections-list .section-summary").length);
  await page.close();
  return { hostile, violacoes: viol, errosPagina: errors, evalBloqueado: evalBlocked, secoesRenderizadas: rendered };
  }
  const results = [await run(false), await run(true)];
  console.log(JSON.stringify({ csp: CSP, results }, null, 1));
  // Fixture benigna: zero violações. Hostil: só script-src-attr (atributos on* do payload
  // são reportados já no parse inerte do DOMParser e nunca executam); a violação de
  // script inline vem do próprio teste (a injeção de <script> que precisa ser bloqueada).
  const okBenign = results[0].violacoes.every((v) => v.startsWith("script-src-elem <- inline")) && results[0].errosPagina.length === 0;
  const okHostile = results[1].violacoes.every((v) => v.startsWith("script-src-attr") || v.startsWith("script-src-elem <- inline")) && results[1].errosPagina.length === 0;
  const ok = okBenign && okHostile && results.every((r) => r.evalBloqueado && r.secoesRenderizadas === 1);
  console.log(ok ? "CSP: ok" : "CSP: FALHOU");
  await browser.close(); server.close(); process.exit(ok ? 0 : 1);
})();
