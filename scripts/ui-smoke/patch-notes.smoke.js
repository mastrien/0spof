// Teste de fumaça do painel de novidades (desktop), com Playwright e Tauri simulado.
//   node scripts/ui-smoke/patch-notes.smoke.js [pasta-de-screenshots]
// Requer `playwright` instalado (npm i playwright) e um Chromium (PLAYWRIGHT_BROWSERS_PATH).
const path = require("path");
const fs = require("fs");
const assert = require("assert");
const { chromium } = require("playwright");

const UI = path.resolve(__dirname, "../../crates/spof-desktop/ui/index.html");
const OUT = process.argv[2] || path.resolve(process.cwd(), "patch-notes-shots");
fs.mkdirSync(OUT, { recursive: true });

const NOTES = [
  { version: "0.6.0", date: "2026-11-28", title: "Painel de novidades", highlights: [
    { kind: "novo", text: "Painel que abre quando o app muda de versão. <b>não é html</b>" },
    { kind: "melhoria", text: "Bolinha avisa notas não vistas." },
    { kind: "correcao", text: "Texto de exemplo de correção." } ] },
  { version: "0.5.0", date: "2026-11-27", title: "Redesign", highlights: [
    { kind: "novo", text: "Busca global (Ctrl K)." } ] },
  { version: "0.4.0", date: "2026-11-23", title: "Exportação", highlights: [
    { kind: "novo", text: "Exportação seletiva de disciplinas." } ] },
];

function initScript(scenario) {
  // Executa antes do app.js: simula o backend do Tauri.
  return `(() => {
    const sc = ${JSON.stringify(scenario)};
    const NOTES = ${JSON.stringify(NOTES)};
    window.__calls = [];
    let seen = sc.seen;
    const cur = "0.6.0";
    const invoke = async (cmd, args) => {
      window.__calls.push(cmd);
      switch (cmd) {
        case "get_patch_notes_state": {
          const open = !seen;
          return { current_version: cur, should_open: open, has_unseen: open,
                   featured: open ? NOTES.slice(0, 2) : NOTES.slice(0, 1) };
        }
        case "mark_patch_notes_seen": if (sc.failMark) throw new Error("disco cheio"); seen = true; return null;
        case "get_patch_notes_history": return NOTES;
        case "get_app_version": return "v0.6.0";
        case "get_system_status": return { courses_count: 0, active_courses_count: 0, muted_courses_count: 0, deadlines_count: 0, outbox_count: 0 };
        case "get_session_info": return { is_authenticated: true, base_url: "https://moodle.exemplo.br" };
        case "get_courses": case "get_upcoming_deadlines": case "get_outbox_items": return [];
        case "get_last_sync_report": return null;
        case "get_storage_info": return { database_bytes: 0, cache_bytes: 0, cache_files: 0 };
        case "get_sync_info": return { running: false, port: null, address: null, token: null, qr_svg: null, url: null };
        case "check_for_updates": return { update_available: false, current_version: "0.6.0", latest_version: "0.6.0", release_url: "", notes: "" };
        default: return null;
      }
    };
    window.__TAURI__ = { core: { invoke }, event: { listen: async () => () => {} } };
  })();`;
}

async function run() {
  const browser = await chromium.launch();
  const results = [];
  const check = (name, fn) => { fn(); results.push("ok  " + name); };

  async function newPage(scenario, width) {
    const ctx = await browser.newContext({ viewport: { width, height: 800 }, deviceScaleFactor: 1 });
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push("pageerror: " + e.message));
    page.on("console", (m) => { if (m.type() === "error") errors.push("console: " + m.text()); });
    await page.addInitScript(initScript(scenario));
    await page.goto("file://" + UI);
    return { page, errors, ctx };
  }

  // Cenário 1: abertura automática (atualização).
  {
    const { page, errors, ctx } = await newPage({ seen: false }, 1280);
    const modal = page.locator("#patch-notes-modal");
    await modal.waitFor({ state: "visible" });
    check("abre sozinho", () => {});
    assert.strictEqual(await modal.getAttribute("role"), "dialog");
    assert.strictEqual(await modal.getAttribute("aria-modal"), "true");
    const labelled = await modal.getAttribute("aria-labelledby");
    assert.match(await page.locator("#" + labelled).innerText(), /Novidades da versão 0\.6\.0/);
    results.push("ok  role=dialog, aria-modal, aria-labelledby com título correto");
    assert.strictEqual(await page.evaluate(() => document.activeElement.id), "btn-patch-notes-ok");
    results.push("ok  foco inicial em \"Entendi\"");
    // Texto do JSON é escapado (não vira HTML).
    assert.strictEqual(await page.locator("#patch-notes-body b").count(), 0);
    assert.ok((await page.locator("#patch-notes-body").innerText()).includes("<b>não é html</b>"));
    results.push("ok  texto do JSON escapado");
    // Selos com texto.
    const chips = await page.locator("#patch-notes-body .chip").allInnerTexts();
    assert.ok(["Novo", "Melhoria", "Correção"].every((t) => chips.includes(t)), String(chips));
    results.push("ok  selos Novo/Melhoria/Correção");
    // Versões anteriores recolhíveis (apenas as não destacadas).
    assert.strictEqual(await page.locator(".patch-history details").count(), 1);
    assert.strictEqual(await page.locator(".patch-history details[open]").count(), 0);
    results.push("ok  anteriores recolhidas (só 0.4.0, as destacadas não repetem)");
    // Bolinha visível, com texto acessível.
    assert.ok(await page.locator("#whats-new-dot").isVisible());
    assert.match(await page.locator("#whats-new-dot .sr-only").textContent(), /não vistas/);
    results.push("ok  bolinha com texto acessível");
    await page.screenshot({ path: path.join(OUT, "01-auto-1280.png") });
    await page.locator(".patch-history summary").click();
    await page.screenshot({ path: path.join(OUT, "02-auto-1280-historico-aberto.png") });

    // Esc fecha, grava, foco volta ao botão da sidebar, bolinha some.
    await page.keyboard.press("Escape");
    assert.ok(await modal.isHidden());
    assert.strictEqual(await page.evaluate(() => document.activeElement.id), "btn-whats-new");
    assert.ok(await page.locator("#whats-new-dot").isHidden());
    assert.ok((await page.evaluate(() => window.__calls)).includes("mark_patch_notes_seen"));
    results.push("ok  Esc fecha, grava como visto, foco volta ao botão da sidebar, bolinha some");

    // Reabertura pela sidebar: mostra só a atual + histórico; sem bolinha.
    await page.locator("#btn-whats-new").click();
    await modal.waitFor({ state: "visible" });
    assert.strictEqual(await page.locator("#patch-notes-body .patch-version").count() >= 1, true);
    assert.strictEqual(await page.evaluate(() => document.activeElement.id), "btn-patch-notes-ok");
    results.push("ok  reabre pela sidebar com foco no \"Entendi\"");
    await page.screenshot({ path: path.join(OUT, "03-sidebar-1280.png") });
    // Clique fora fecha.
    await page.mouse.click(5, 5);
    assert.ok(await modal.isHidden());
    results.push("ok  clicar fora fecha");
    // "Entendi" fecha.
    await page.locator("#btn-whats-new").click();
    await page.locator("#btn-patch-notes-ok").click();
    assert.ok(await modal.isHidden());
    results.push("ok  \"Entendi\" fecha");
    // Tab fica preso no diálogo.
    await page.locator("#btn-whats-new").click();
    for (let i = 0; i < 8; i++) await page.keyboard.press("Tab");
    assert.ok(await page.evaluate(() => !!document.activeElement.closest("#patch-notes-modal")));
    results.push("ok  foco preso no diálogo");
    await page.keyboard.press("Escape");

    // Ordem na sidebar: nav -> botão Novidades -> cartão de sessão.
    const order = await page.evaluate(() => {
      const y = (sel) => document.querySelector(sel).getBoundingClientRect();
      const nav = y(".nav-menu"), wn = y("#btn-whats-new"), card = y(".session-card");
      const parent = document.querySelector("#btn-whats-new").parentElement.className;
      const next = document.querySelector("#btn-whats-new").nextElementSibling.className;
      return { navBottom: nav.bottom, wnTop: wn.top, wnBottom: wn.bottom, cardTop: card.top, parent, next };
    });
    assert.ok(order.navBottom <= order.wnTop + 1 && order.wnBottom <= order.cardTop + 1, JSON.stringify(order));
    assert.strictEqual(order.next, "session-card");
    results.push("ok  Novidades fica entre a navegação e o cartão de sessão (imediatamente acima dele)");
    await page.screenshot({ path: path.join(OUT, "04-sidebar-fechado-1280.png") });
    assert.deepStrictEqual(errors, []);
    results.push("ok  sem erros de JS (cenário 1)");
    await ctx.close();
  }

  // Cenário 2: sem novidades -> não abre, sem bolinha.
  {
    const { page, errors, ctx } = await newPage({ seen: true }, 1100);
    await page.waitForFunction(() => window.__calls.includes("get_patch_notes_state"));
    await page.waitForTimeout(300);
    assert.ok(await page.locator("#patch-notes-modal").isHidden());
    assert.ok(await page.locator("#whats-new-dot").isHidden());
    results.push("ok  mesma versão: não abre e sem bolinha");
    await page.screenshot({ path: path.join(OUT, "05-sem-novidades-1100.png") });
    await page.locator("#btn-whats-new").click();
    await page.locator("#patch-notes-modal").waitFor({ state: "visible" });
    await page.screenshot({ path: path.join(OUT, "06-sidebar-1100.png") });
    await page.keyboard.press("Escape");
    assert.deepStrictEqual(errors, []);
    results.push("ok  sem erros de JS (cenário 2)");
    await ctx.close();
  }

  // Cenário 3: abertura automática a 1100 px e falha ao gravar não quebra nem reabre.
  {
    const { page, errors, ctx } = await newPage({ seen: false, failMark: true }, 1100);
    await page.locator("#patch-notes-modal").waitFor({ state: "visible" });
    await page.screenshot({ path: path.join(OUT, "07-auto-1100.png") });
    await page.locator("#btn-patch-notes-ok").click();
    assert.ok(await page.locator("#patch-notes-modal").isHidden());
    await page.waitForTimeout(300);
    assert.ok(await page.locator("#patch-notes-modal").isHidden());
    assert.strictEqual((await page.evaluate(() => window.__calls)).filter((c) => c === "get_patch_notes_state").length, 1);
    results.push("ok  falha ao gravar: fecha, não reabre em loop");
    // Só o aviso esperado (console.warn) — nenhum erro.
    assert.deepStrictEqual(errors, []);
    results.push("ok  sem erros de JS (cenário 3)");
    await ctx.close();
  }

  await browser.close();
  console.log(results.join("\n"));
  console.log(`\n${results.length} verificações passaram. Screenshots em ${OUT}`);
}

run().catch((e) => { console.error(e); process.exit(1); });
