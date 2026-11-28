// Visualizador offline no Chromium com a CSP real do tauri.conf.json.
//   PLAYWRIGHT=... CHROME=... SHOTS=pasta node ui-tests/offline.browser.js
const http = require("http"), fs = require("fs"), path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const UI = path.join(__dirname, "..", "ui");
const CSP = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "tauri.conf.json"), "utf8")).app.security.csp;
const fx = require("./offline-fixtures.json");
const { OFFLINE_PAGE } = require("./offline-page.js");
const SHOTS = process.env.SHOTS;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="3000" height="1000" viewBox="0 0 3000 1000" onload="window.__pwned=\'svg\'"><script>window.__pwned="svg-script"</script><rect width="3000" height="1000" fill="#2a6ad8"/><text x="100" y="500" font-size="200" fill="white">SVG offline</text></svg>';
const PAGES = {
  "/c/legit.html": { kind: "html", title: "Livro de Redes", content: OFFLINE_PAGE.legit },
  "/c/hostil.htm": { kind: "html", title: "Livro hostil", content: OFFLINE_PAGE.hostile },
  "/c/fig.svg": { kind: "svg", content: "data:image/svg+xml;base64," + Buffer.from(SVG).toString("base64") },
  "/c/big.html": new Error("Arquivo grande demais para o visualizador (5 MB no máximo)"),
  "/c/sumiu.html": new Error("Arquivo não encontrado"),
};
const acts = [
  ["legit.html", "page"], ["hostil.htm", "page"], ["fig.svg", "resource"], ["big.html", "page"], ["sumiu.html", "page"],
  ["aula.pdf", "resource"], ["video.mkv", "resource"], ["disco.img", "resource"], ["blob.bin", "resource"],
].map(([f, t], i) => ({ id: 100 + i, title: f, activity_type: t, is_submitted: false, description: "", url: null, local_file_path: "/c/" + f }));

let failures = 0;
const check = (cond, msg) => { if (!cond) { failures++; console.log("FALHOU: " + msg); } else console.log("ok: " + msg); };

(async () => {
  const server = http.createServer((req, res) => {
    const f = path.join(UI, req.url === "/" ? "index.html" : req.url.split("?")[0]);
    if (!f.startsWith(UI) || !fs.existsSync(f)) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { "content-type": types[path.extname(f)] || "text/plain", "content-security-policy": CSP });
    res.end(fs.readFileSync(f));
  }).listen(0);
  const port = server.address().port;
  const browser = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
  for (const width of [1280, 1100]) {
    console.log("== largura " + width);
    const page = await browser.newPage({ viewport: { width, height: 820 } });
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    page.on("dialog", (d) => d.dismiss());
    await page.route("https://moodle.test/**", (r) => r.fulfill({ status: 200, contentType: "image/png", body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg==", "base64") }));
    await page.addInitScript(({ acts, pages, caps }) => {
      window.__viol = []; window.__opened = [];
      document.addEventListener("securitypolicyviolation", (e) => window.__viol.push(e.violatedDirective + " <- " + (e.blockedURI || "inline")));
      const sections = [{ id: 1, name: "Semana 1", summary: "", activities: acts }];
      const course = { id: 1, shortname: "TST", fullname: "Teste", is_muted: false, sections_count: 1, activities_count: acts.length, next_deadline: null };
      window.__TAURI__ = { core: { invoke: async (cmd, args) => {
        switch (cmd) {
          case "get_course_details": return sections;
          case "get_courses": return [course];
          case "get_open_capabilities": return caps;
          case "read_offline_page": { const p = pages[args.path]; if (p && p.__err) throw p.__err; if (!p) throw "Arquivo não encontrado"; return p; }
          case "open_target": window.__opened.push(args.target); return null;
          case "get_patch_notes_state": return { current_version: "0.5.0", featured: [], should_open: false, has_unseen: false };
          case "get_patch_notes_history": return [];
          case "get_app_version": return "0.5.0";
          default: return cmd.startsWith("get_") || cmd.startsWith("search") ? [] : null;
        } } }, event: { listen: async () => () => {} }, dialog: { open: async () => null } };
    }, { acts, caps: fx.caps, pages: Object.fromEntries(Object.entries(PAGES).map(([k, v]) => [k, v instanceof Error ? { __err: v.message } : v])) });
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.waitForTimeout(500);
    await page.evaluate(() => { switchTab("courses"); cachedCourses = [{ id: 1, shortname: "TST", fullname: "Teste", is_muted: false }]; return openCourseDetail(1); });
    await page.waitForTimeout(600);

    const btn = (name) => page.locator(".activity-card", { hasText: name }).locator("button.btn-secondary").first();
    const label = async (name) => (await btn(name).innerText()).trim();
    check((await label("legit.html")) === "Ver offline", "html -> Ver offline");
    check((await label("fig.svg")) === "Ver offline", "svg -> Ver offline");
    check((await label("aula.pdf")) === "Abrir cópia offline", "pdf -> Abrir cópia offline");
    check((await label("video.mkv")) === "Abrir cópia offline", "mkv -> Abrir cópia offline");
    for (const n of ["disco.img", "blob.bin"]) {
      const b = btn(n);
      check((await b.getAttribute("aria-disabled")) === "true" && /não pode ser aberto pelo app/.test(await b.getAttribute("title")), n + " -> indisponível com explicação");
      await b.click({ force: true });
      check(await page.evaluate(() => window.__opened.length === 0), n + " não chama open_target");
    }

    const modal = page.locator("#offline-viewer-modal");
    const body = page.locator("#offline-viewer-body");
    // --- HTML legítimo
    const opener = btn("legit.html");
    await opener.focus(); await opener.click();
    await page.waitForTimeout(400);
    check(await modal.isVisible(), "modal abre");
    check((await modal.getAttribute("role")) === "dialog" && (await modal.getAttribute("aria-modal")) === "true", "role=dialog aria-modal");
    check(await page.evaluate(() => document.activeElement.id === "btn-close-offline-viewer"), "foco inicial no fechar");
    check((await page.locator("#offline-viewer-title").innerText()) === "Livro de Redes", "título do arquivo");
    check(/Conteúdo sanitizado: scripts e formulários foram removidos/.test(await modal.innerText()), "nota de sanitização");
    check((await body.locator("h1, h2, ul li, ol li, table th, pre").count()) >= 6, "títulos/listas/tabela/pre renderizados");
    check((await body.locator("em", { hasText: "Diagrama relativo" }).count()) === 1 && (await body.locator("img[src^='img/']").count()) === 0, "imagem relativa vira texto alternativo");
    const geo = await page.evaluate(() => {
      const b = document.getElementById("offline-viewer-body"), r = b.getBoundingClientRect();
      const out = (el) => el.getBoundingClientRect().right <= r.right + 1;
      return { hscroll: b.scrollWidth > b.clientWidth + 1, imgs: [...b.querySelectorAll("img")].every(out), table: [...b.querySelectorAll("table")].every(out), pre: [...b.querySelectorAll("pre")].every(out), page: document.documentElement.scrollWidth <= window.innerWidth };
    });
    check(!geo.hscroll && geo.imgs && geo.table && geo.pre && geo.page, "mídia contida: " + JSON.stringify(geo));
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/viewer-html-${width}.png` });
    await body.locator("a[href^='https://']").first().click();
    check(await page.evaluate(() => JSON.stringify(window.__opened)) === JSON.stringify(["https://moodle.test/ok"]), "link externo vai por open_target exatamente uma vez: " + (await page.evaluate(() => JSON.stringify(window.__opened))));
    check((await body.locator("a").first().getAttribute("rel")) === "noopener noreferrer", "rel=noopener");
    // Tab preso
    let inside = true;
    for (let i = 0; i < 8; i++) { await page.keyboard.press("Tab"); inside = inside && (await page.evaluate(() => document.getElementById("offline-viewer-modal").contains(document.activeElement))); }
    for (let i = 0; i < 5; i++) { await page.keyboard.press("Shift+Tab"); inside = inside && (await page.evaluate(() => document.getElementById("offline-viewer-modal").contains(document.activeElement))); }
    check(inside, "Tab/Shift+Tab presos no modal");
    await page.keyboard.press("Escape");
    check(!(await modal.isVisible()), "Esc fecha");
    check(await page.evaluate((t) => document.activeElement.textContent.trim() === "Ver offline" && document.activeElement.closest(".activity-card").textContent.includes(t), "legit.html"), "foco volta ao botão que abriu");

    // --- Fechar por botão e por clique fora
    await btn("legit.html").click(); await page.waitForTimeout(200);
    await page.click("#btn-close-offline-viewer");
    check(!(await modal.isVisible()), "botão fechar fecha");
    await btn("legit.html").click(); await page.waitForTimeout(200);
    await page.mouse.click(5, 5);
    check(!(await modal.isVisible()), "clicar fora fecha");
    await page.evaluate(() => { window.__opened.length = 0; });

    // --- HTML hostil
    await btn("hostil.htm").click(); await page.waitForTimeout(500);
    const hostile = await page.evaluate(() => ({
      pwned: window.__pwned, bad: document.querySelectorAll("#offline-viewer-body script, #offline-viewer-body iframe, #offline-viewer-body form, #offline-viewer-body input, #offline-viewer-body base, #offline-viewer-body meta, #offline-viewer-body svg, #offline-viewer-body object, #offline-viewer-body embed").length,
      on: [...document.querySelectorAll("#offline-viewer-body *")].filter((e) => [...e.attributes].some((a) => /^on|srcdoc|formaction/i.test(a.name))).length,
      js: [...document.querySelectorAll("#offline-viewer-body [href]")].filter((a) => !/^https?:/i.test(a.getAttribute("href"))).length,
      baseURI: document.baseURI, text: document.getElementById("offline-viewer-body").innerText }));
    check(hostile.pwned === undefined, "nenhum script executou (__pwned indefinido)");
    check(hostile.bad === 0 && hostile.on === 0 && hostile.js === 0, "sem script/iframe/form/base/meta/svg/on*/javascript:");
    check(hostile.baseURI.startsWith("http://127.0.0.1"), "base href ignorado");
    check(/Capítulo 1/.test(hostile.text) && /fim/.test(hostile.text), "texto legítimo preservado");
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/viewer-hostil-${width}.png` });
    await page.keyboard.press("Escape");

    // --- SVG
    await btn("fig.svg").click(); await page.waitForTimeout(500);
    const svg = await page.evaluate(() => { const b = document.getElementById("offline-viewer-body"); const i = b.querySelector("img.offline-viewer-svg"); return { img: !!i, src: i && i.src.slice(0, 26), svgEl: b.querySelectorAll("svg, script").length, w: i && i.getBoundingClientRect().right <= b.getBoundingClientRect().right + 1, nat: i && i.naturalWidth, pwned: window.__pwned }; });
    check(svg.img && svg.src === "data:image/svg+xml;base64," && svg.svgEl === 0, "SVG só em <img> data URI, sem <svg> no DOM");
    check(svg.w && svg.nat === 3000 && svg.pwned === undefined, "SVG grande contido e sem script executado");
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/viewer-svg-${width}.png` });
    await page.keyboard.press("Escape");

    // --- Erros do backend
    for (const [n, re] of [["big.html", /grande demais/], ["sumiu.html", /não encontrado/i]]) {
      await btn(n).click(); await page.waitForTimeout(300);
      check(re.test(await body.innerText()) && (await body.locator("[role=alert]").count()) === 1, n + ": erro claro com role=alert");
      if (SHOTS && n === "big.html") await page.screenshot({ path: `${SHOTS}/viewer-erro-${width}.png` });
      await page.keyboard.press("Escape");
    }
    // --- Dois modais: nunca um sobre o outro; Esc fecha só o que está aberto
    const pn = page.locator("#patch-notes-modal");
    await page.evaluate(() => openPatchNotes({ current_version: "0.5.0", featured: [{ version: "0.5.0", title: "T", highlights: [{ text: "x", kind: "novo" }] }] }, null));
    check(await pn.isVisible(), "Novidades abre");
    await btn("legit.html").dispatchEvent("click"); await page.waitForTimeout(300);
    check(!(await modal.isVisible()), "visualizador não abre com Novidades aberto");
    await page.keyboard.press("Escape"); await page.waitForTimeout(200);
    check(!(await pn.isVisible()) && !(await modal.isVisible()), "Esc fecha só Novidades");
    await btn("legit.html").click(); await page.waitForTimeout(300);
    await page.evaluate(() => openPatchNotes({ current_version: "0.5.0", featured: [] }, null));
    check(!(await pn.isVisible()) && (await modal.isVisible()), "Novidades não abre sobre o visualizador");
    await page.keyboard.press("Escape");
    check(!(await modal.isVisible()), "Esc fecha o visualizador");
    const viol = await page.evaluate(() => window.__viol);
    const badViol = viol.filter((v) => !/^(script-src-attr|script-src-elem <- inline|base-uri <- https:\/\/evil\.test\/)/.test(v));
    check(badViol.length === 0 && errors.length === 0, "sem violações de CSP inesperadas nem erros de página: " + JSON.stringify({ viol, errors }));
    await page.close();
  }
  await browser.close(); server.close();
  console.log(failures ? `OFFLINE: ${failures} FALHA(S)` : "OFFLINE: ok");
  process.exit(failures ? 1 : 0);
})();
