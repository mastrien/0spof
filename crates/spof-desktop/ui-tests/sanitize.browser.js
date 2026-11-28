// Teste em Chromium (Playwright) com mock do Tauri.
//   PLAYWRIGHT=/caminho/playwright CHROME=/caminho/chrome node ui-tests/sanitize.browser.js
const path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const { XSS, LEGIT } = require("./sanitize-cases.js");
const UI = path.join(__dirname, "..", "ui");

(async () => {
  const browser = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  let pass = 0, fail = 0;
  const check = (ok, msg) => { if (ok) pass++; else { fail++; console.log("FALHOU:", msg); } };
  const dialogs = [];
  page.on("dialog", (d) => { dialogs.push(d.message()); d.dismiss(); });

  const e2eSections = [{
    id: 1, name: "Semana 1",
    summary: LEGIT.map((c) => c[1]).join("") + XSS.map((c) => c[1]).slice(0, 34).join(""),
    activities: [{ id: 10, title: "A", activity_type: "page", is_submitted: false,
      description: `<p>desc <b>ok</b></p><img src=x onerror="window.__pwned=1"><a href="javascript:window.__pwned=1">j</a>` }],
  }];
  await page.addInitScript((sections) => {
    window.__TAURI__ = { core: { invoke: async (cmd) => {
      if (cmd === "get_course_details") return sections;
      if (cmd === "get_patch_notes_state") return { current_version: "0.5.0", featured: [], show: false };
      return cmd.startsWith("get_") ? [] : null;
    } }, event: { listen: async () => () => {} } };
  }, e2eSections);
  await page.goto("file://" + path.join(UI, "index.html"));

  // A) casos isolados, saída inserida num elemento vivo
  const res = await page.evaluate(({ XSS, LEGIT }) => {
    const out = [];
    window.__pwned = 0;
    for (const [name, input, forbid, keep] of [...XSS.map((c) => [...c]), ...LEGIT.map((c) => [c[0], c[1], [], c[2]])]) {
      const html = SpofSanitize.sanitizeMoodleHtml(input);
      const host = document.createElement("div");
      host.innerHTML = html; // vivo, como o app faz
      const bad = [];
      host.querySelectorAll("*").forEach((el) => {
        if (!/^(a|abbr|b|blockquote|br|caption|cite|code|col|colgroup|dd|del|details|div|dl|dt|em|figcaption|figure|h[1-6]|hr|i|img|ins|kbd|li|mark|ol|p|pre|q|s|samp|small|span|strong|sub|summary|sup|table|tbody|td|tfoot|th|thead|tr|u|ul|var)$/.test(el.localName)) bad.push(el.localName);
        for (const a of el.attributes) if (/^on/i.test(a.name) || a.name === "srcdoc") bad.push(a.name);
      });
      const again = SpofSanitize.sanitizeMoodleHtml(host.innerHTML);
      out.push({ name, html, bad, stable: again === html, forbid: forbid.map(String), keep: keep.map(String) });
    }
    return out;
  }, { XSS: XSS.map((c) => [c[0], c[1], c[2].map(String), c[3].map(String)]), LEGIT: LEGIT.map((c) => [c[0], c[1], c[2].map(String)]) });
  for (const r of res) {
    check(r.bad.length === 0, `${r.name}: ${r.bad}`);
    check(r.stable, `${r.name}: reparse instável`);
    for (const f of r.forbid) { const m = f.match(/^\/(.*)\/([a-z]*)$/s); check(!new RegExp(m[1], m[2]).test(r.html), `${r.name}: proibido ${f} em ${r.html.slice(0, 120)}`); }
    for (const k of r.keep) { const m = k.match(/^\/(.*)\/([a-z]*)$/s); check(new RegExp(m[1], m[2]).test(r.html), `${r.name}: faltou ${k} em ${r.html.slice(0, 120)}`); }
  }
  await page.waitForTimeout(500);
  check((await page.evaluate(() => window.__pwned)) === 0, "payload executou (casos isolados)");

  // B) fim a fim: tela de detalhe da disciplina
  await page.evaluate(() => { switchTab("courses"); cachedCourses = [{ id: 1, shortname: "T", fullname: "T", is_muted: false }]; return openCourseDetail(1); });
  await page.waitForTimeout(1200);
  const e2e = await page.evaluate(() => {
    const c = document.getElementById("course-sections-list");
    const scoped = c.querySelectorAll(".section-summary *, .activity-description *");
    const bad = [...scoped].filter((el) => ["script", "style", "iframe", "object", "embed", "svg", "math", "form", "input"].includes(el.localName)
      || [...el.attributes].some((a) => /^on/i.test(a.name) || a.name === "srcdoc" || (a.name === "href" && !/^https?:/i.test(a.value)))).length;
    return { bad, pwned: window.__pwned, legit: c.querySelectorAll(".section-summary table, .section-summary ul li, .section-summary a[href^='https://moodle.test'], .section-summary b").length, desc: c.querySelector(".activity-description")?.innerHTML };
  });
  check(e2e.bad === 0, "e2e: elementos perigosos no DOM");
  check(e2e.pwned === 0, "e2e: payload executou");
  check(e2e.legit > 0, "e2e: conteúdo legítimo sumiu " + JSON.stringify(e2e).slice(0,300));
  check(/<p>desc <b>ok<\/b><\/p>/.test(e2e.desc) && !/onerror|javascript/.test(e2e.desc), "e2e: descrição da atividade");
  check(dialogs.length === 0, "dialogs inesperados: " + dialogs);

  console.log(`navegador: ${pass} verificações ok, ${fail} falhas, ${res.length} casos`);
  await browser.close();
  process.exit(fail ? 1 : 0);
})();
