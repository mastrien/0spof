/*
 * Decide o que o app faz com um arquivo local do cache: "view" (visualizador
 * offline interno), "open" (sistema abre) ou "unsupported". Função pura.
 * As listas de extensões NÃO são duplicadas aqui: vêm do backend
 * (`get_open_capabilities`). Um teste de paridade (ui-tests/offline-fixtures.json,
 * lido também por um teste Rust) trava a higiene de nomes entre os dois lados.
 */
(function (root) {
  "use strict";

  function fileName(path) {
    var s = String(path == null ? "" : path);
    return s.slice(Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\")) + 1);
  }

  // Mesma higiene do backend (safe_extension_in): sem ponto/espaço no fim,
  // sem ':' (stream alternativo), sem controles; extensão = última, em caixa baixa.
  function extensionOf(name) {
    var n = String(name);
    if (/[ .]$/.test(n) || n.indexOf(":") >= 0 || /[\u0000-\u001f\u007f-\u009f]/.test(n)) return null;
    var i = n.lastIndexOf(".");
    if (i <= 0) return null;
    // minúsculas ASCII-only (toLowerCase() converte p.ex. o sinal Kelvin em "k"), como o Rust
    return n.slice(i + 1).replace(/[A-Z]/g, function (c) { return String.fromCharCode(c.charCodeAt(0) + 32); });
  }

  function classifyLocalFile(path, caps) {
    if (!caps || !Array.isArray(caps.open_extensions) || !Array.isArray(caps.view_extensions)) {
      return "open"; // backend antigo: mantém o comportamento anterior (o backend valida)
    }
    var ext = extensionOf(fileName(path));
    if (!ext) return "unsupported";
    if (caps.view_extensions.indexOf(ext) >= 0) return "view";
    if (caps.open_extensions.indexOf(ext) >= 0) return "open";
    return "unsupported";
  }

  function isPdfFile(path) {
    return extensionOf(fileName(path)) === "pdf";
  }

  var api = {
    fileName: fileName,
    extensionOf: extensionOf,
    classifyLocalFile: classifyLocalFile,
    isPdfFile: isPdfFile,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.SpofOfflineCaps = api;
})(typeof window !== "undefined" ? window : typeof globalThis !== "undefined" ? globalThis : this);
