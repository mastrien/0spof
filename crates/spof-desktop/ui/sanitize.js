/*
 * Sanitizador do HTML que vem do Moodle (resumos de seção, descrições de
 * atividade). Módulo puro, sem dependência de rede: carregado por index.html
 * (expõe window.SpofSanitize) e também usável em Node (module.exports), com
 * um DOMParser injetado (ex.: jsdom).
 *
 * Estratégia: o HTML é parseado por DOMParser (documento inerte: sem scripts,
 * sem carregamento de recursos), a árvore é percorrida e uma NOVA saída é
 * montada em string só com tags/atributos da allowlist, com texto e valores
 * de atributo escapados por nós. Nunca se usa innerHTML num elemento vivo para
 * parsear. Como a saída só contém elementos "simples" (sem svg/math/style/
 * noscript/template), reparsear a string é estável (sem mXSS).
 *
 * Política sobre mídia incorporada: <iframe>, <embed>, <object>, <video> e
 * <audio> NÃO são mantidos. Embeds remotos executam código de terceiros dentro
 * do app (e a CSP não os permite); se houver uma URL http(s), vira um link
 * "Abrir conteúdo incorporado" que abre no navegador do sistema.
 */
(function (root) {
  "use strict";

  var ALLOWED_TAGS = {
    a: 1, abbr: 1, b: 1, blockquote: 1, br: 1, caption: 1, cite: 1, code: 1,
    col: 1, colgroup: 1, dd: 1, del: 1, details: 1, div: 1, dl: 1, dt: 1,
    em: 1, figcaption: 1, figure: 1, h1: 1, h2: 1, h3: 1, h4: 1, h5: 1, h6: 1,
    hr: 1, i: 1, img: 1, ins: 1, kbd: 1, li: 1, mark: 1, ol: 1, p: 1, pre: 1,
    q: 1, s: 1, samp: 1, small: 1, span: 1, strong: 1, sub: 1, summary: 1,
    sup: 1, table: 1, tbody: 1, td: 1, tfoot: 1, th: 1, thead: 1, tr: 1,
    u: 1, ul: 1, var: 1,
  };

  // Removidos junto com todo o conteúdo.
  var DROP_WITH_CONTENT = {
    script: 1, style: 1, noscript: 1, template: 1, applet: 1, svg: 1, math: 1,
    head: 1, title: 1, textarea: 1, select: 1, option: 1, datalist: 1,
    frame: 1, frameset: 1, noembed: 1, noframes: 1, xmp: 1, plaintext: 1,
    canvas: 1,
  };

  // Mídia incorporada: vira link quando há URL http(s).
  var EMBED_URL_ATTR = { iframe: "src", embed: "src", object: "data", video: "src", audio: "src" };

  var VOID_TAGS = { br: 1, hr: 1, img: 1, col: 1 };

  var STYLE_PROPS = {
    "color": 1, "background-color": 1, "text-align": 1, "font-weight": 1,
    "font-style": 1, "text-decoration": 1,
  };

  var MAX_DEPTH = 100;

  function escText(s) {
    return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  function escAttr(s) {
    return String(s)
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  // Remove controles e espaços Unicode: navegadores ignoram tab/CR/LF dentro
  // do esquema ("java\nscript:"), então comparamos sempre a forma limpa.
  function compact(v) {
    return String(v == null ? "" : v).replace(/[\u0000-\u0020\u007f-\u00a0\u1680\u180e\u2000-\u200f\u2028-\u202f\u205f-\u206f\u3000\ufeff]/g, "");
  }

  // Só http(s) absoluto. Devolve a URL normalizada ou null.
  function safeHttpUrl(v) {
    var c = compact(v);
    if (!/^https?:\/\/[^\/?#]/i.test(c)) return null;
    try {
      var u = new URL(c);
      if (u.protocol !== "http:" && u.protocol !== "https:") return null;
      return u.href;
    } catch (_) {
      return null;
    }
  }

  // Imagem: http(s) ou data:image raster (sem svg+xml, que pode conter script).
  function safeImgSrc(v) {
    var http = safeHttpUrl(v);
    if (http) return http;
    var c = compact(v);
    if (/^data:image\/(png|jpe?g|gif|webp|bmp|avif);base64,[a-z0-9+\/]+=*$/i.test(c)) return c;
    return null;
  }

  function cleanStyle(value) {
    var out = [];
    String(value || "").split(";").forEach(function (decl) {
      var i = decl.indexOf(":");
      if (i < 0) return;
      var prop = decl.slice(0, i).trim().toLowerCase();
      var val = decl.slice(i + 1).trim().toLowerCase();
      if (!STYLE_PROPS[prop] || !val || val.length > 60) return;
      if (!/^[a-z0-9#%.,()\s-]+$/.test(val)) return;
      if (/url|expression|javascript|var\(|calc\(|image|attr\(/.test(val)) return;
      var parens = val.match(/[a-z-]*\(/g) || [];
      for (var k = 0; k < parens.length; k++) {
        if (!/^(rgb|rgba|hsl|hsla)\($/.test(parens[k])) return;
      }
      out.push(prop + ":" + val);
    });
    return out.join(";");
  }

  function digits(v, max) {
    var s = String(v == null ? "" : v).trim();
    return /^\d{1,5}$/.test(s) && Number(s) <= max ? s : null;
  }

  function stylePxDim(styleValue, propName, max) {
    var out = null;
    String(styleValue || "").split(";").forEach(function (decl) {
      var i = decl.indexOf(":");
      if (i < 0) return;
      var prop = decl.slice(0, i).trim().toLowerCase();
      var val = decl.slice(i + 1).trim().toLowerCase();
      if (prop !== propName) return;
      var m = /^(\d{1,5})(?:\.\d+)?px$/.exec(val);
      if (m && Number(m[1]) >= 1 && Number(m[1]) <= max) out = String(Number(m[1]));
    });
    return out;
  }

  function isMoodleIconImg(el, safeSrc) {
    var cls = el.hasAttribute("class") ? el.getAttribute("class") : "";
    if (/\b(?:icon|iconlarge|iconsmall|activityicon|modicon|fp-icon)\b/i.test(cls || "")) {
      return true;
    }
    var src = String(safeSrc || "");
    return /\/theme\/image\.php(?:[/?]|$)/i.test(src) || /\/pix\/(?:f|i|t|e|g|m|u)\//i.test(src);
  }

  function attrsFor(tag, el) {
    var out = "";
    function add(name, val) {
      out += " " + name + '="' + escAttr(val) + '"';
    }
    function get(n) {
      return el.hasAttribute(n) ? el.getAttribute(n) : null;
    }
    var title = get("title");
    if (title != null) add("title", title);
    var lang = get("lang");
    if (lang != null && /^[a-z]{2,3}(-[a-z0-9]{2,8})*$/i.test(lang.trim())) add("lang", lang.trim());
    var dir = get("dir");
    if (dir != null && /^(ltr|rtl)$/i.test(dir.trim())) add("dir", dir.trim().toLowerCase());
    var st = get("style");
    if (st != null) {
      var cs = cleanStyle(st);
      if (cs) add("style", cs);
    }
    if (tag === "a") {
      add("href", el._safeHref);
      add("target", "_blank");
      add("rel", "noopener noreferrer");
    } else if (tag === "img") {
      add("src", el._safeSrc);
      add("alt", get("alt") || "");
      var w = digits(get("width"), 20000) || stylePxDim(st, "width", 20000);
      var h = digits(get("height"), 20000) || stylePxDim(st, "height", 20000);
      if (isMoodleIconImg(el, el._safeSrc)) {
        if (!w && !h) {
          w = "20";
          h = "20";
        } else if (!w) {
          w = h;
        } else if (!h) {
          h = w;
        }
      }
      if (w) add("width", w);
      if (h) add("height", h);
      add("loading", "lazy");
      add("referrerpolicy", "no-referrer");
    } else if (tag === "td" || tag === "th") {
      var cspan = digits(get("colspan"), 1000);
      var rspan = digits(get("rowspan"), 1000);
      if (cspan) add("colspan", cspan);
      if (rspan) add("rowspan", rspan);
      var scope = get("scope");
      if (scope && /^(row|col|rowgroup|colgroup)$/i.test(scope.trim())) add("scope", scope.trim().toLowerCase());
    } else if (tag === "col") {
      var span = digits(get("span"), 1000);
      if (span) add("span", span);
    } else if (tag === "ol") {
      var start = get("start");
      if (start != null && /^-?\d{1,6}$/.test(start.trim())) add("start", start.trim());
    }
    return out;
  }

  function embedLink(tag, el) {
    var attr = EMBED_URL_ATTR[tag];
    var raw = el.getAttribute(attr);
    if (!raw && (tag === "video" || tag === "audio")) {
      var srcEl = el.querySelector("source[src]");
      raw = srcEl ? srcEl.getAttribute("src") : null;
    }
    var url = raw ? safeHttpUrl(raw) : null;
    if (!url) return "";
    var host = "";
    try {
      host = new URL(url).hostname;
    } catch (_) {}
    return (
      '<a href="' + escAttr(url) + '" target="_blank" rel="noopener noreferrer">' +
      "Abrir conteúdo incorporado" + (host ? " (" + escText(host) + ")" : "") + "</a>"
    );
  }

  function walk(node, depth) {
    if (depth > MAX_DEPTH) return "";
    var out = "";
    for (var n = node.firstChild; n; n = n.nextSibling) {
      if (n.nodeType === 3) {
        out += escText(n.nodeValue);
        continue;
      }
      if (n.nodeType !== 1) continue; // comentários, PIs, etc.
      var tag = String(n.localName || "").toLowerCase();
      // Elementos fora do namespace HTML (svg/math aninhados em trilhas de
      // parsing exóticas) nunca passam, mesmo com nome "permitido".
      if (n.namespaceURI && n.namespaceURI !== "http://www.w3.org/1999/xhtml") continue;
      if (DROP_WITH_CONTENT[tag]) continue;
      if (EMBED_URL_ATTR[tag]) {
        out += embedLink(tag, n);
        continue;
      }
      if (!ALLOWED_TAGS[tag]) {
        out += walk(n, depth + 1); // desembrulha, mantém o texto
        continue;
      }
      if (tag === "a") {
        var href = n.hasAttribute("href") ? safeHttpUrl(n.getAttribute("href")) : null;
        if (!href) {
          out += walk(n, depth + 1);
          continue;
        }
        n._safeHref = href;
      } else if (tag === "img") {
        var src = n.hasAttribute("src") ? safeImgSrc(n.getAttribute("src")) : null;
        if (!src) {
          // Opt-in (visualizador offline): imagem relativa/inválida vira o texto
          // alternativo, em itálico, para não deixar um buraco no layout.
          var alt = keepAltOfDroppedImages ? (n.getAttribute("alt") || "").trim() : "";
          if (alt) out += "<em>[" + escText(alt.slice(0, 200)) + "]</em>";
          continue;
        }
        n._safeSrc = src;
      }
      var open = "<" + tag + attrsFor(tag, n) + ">";
      out += VOID_TAGS[tag] ? open : open + walk(n, depth + 1) + "</" + tag + ">";
    }
    return out;
  }

  var keepAltOfDroppedImages = false;

  function getParserCtor(opts) {
    if (opts && opts.DOMParser) return opts.DOMParser;
    if (typeof DOMParser !== "undefined") return DOMParser;
    return null;
  }

  /**
   * Sanitiza uma string HTML e devolve uma string HTML segura.
   * Sem DOMParser disponível, falha fechado: devolve só texto escapado.
   */
  function sanitizeMoodleHtml(html, opts) {
    if (html == null || html === "") return "";
    var src = String(html);
    var Ctor = getParserCtor(opts);
    if (!Ctor) return escText(src);
    var doc = new Ctor().parseFromString("<!doctype html><body>" + src, "text/html");
    if (!doc || !doc.body) return escText(src);
    keepAltOfDroppedImages = !!(opts && opts.keepAltOfDroppedImages);
    try {
      return walk(doc.body, 0);
    } finally {
      keepAltOfDroppedImages = false;
    }
  }

  var api = {
    sanitizeMoodleHtml: sanitizeMoodleHtml,
    safeHttpUrl: safeHttpUrl,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.SpofSanitize = api;
})(typeof window !== "undefined" ? window : typeof globalThis !== "undefined" ? globalThis : this);
