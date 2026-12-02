/*
 * Leitor de PDF offline embutido (Desktop): usa pdf.js empacotado localmente
 * (vendor/pdf.min.js + vendor/pdf.worker.min.js) e recebe os bytes pelo comando
 * IPC binário `read_offline_pdf`, respeitando a CSP (sem eval, sem frames, sem
 * acesso à rede).
 */
(function (root) {
  "use strict";

  var MIN_ZOOM = 0.5;
  var MAX_ZOOM = 3.0;
  var ZOOM_STEP = 0.25;

  function clampPage(page, total) {
    var t = Number(total);
    if (!Number.isFinite(t) || t < 1) return 1;
    var p = Math.floor(Number(page));
    if (!Number.isFinite(p) || p < 1) return 1;
    if (p > Math.floor(t)) return Math.floor(t);
    return p;
  }

  function stepZoom(current, delta) {
    var base = Number(current);
    if (!Number.isFinite(base)) base = 1;
    var next = Math.round((base + Number(delta || 0) * ZOOM_STEP) * 100) / 100;
    if (next < MIN_ZOOM) return MIN_ZOOM;
    if (next > MAX_ZOOM) return MAX_ZOOM;
    return next;
  }

  function computeFitScale(stageWidth, pageWidthAtScale1) {
    var sw = Number(stageWidth);
    var pw = Number(pageWidthAtScale1);
    if (!Number.isFinite(sw) || sw <= 0 || !Number.isFinite(pw) || pw <= 0) return 1;
    var usable = Math.max(sw - 36, 200);
    var raw = Math.round((usable / pw) * 100) / 100;
    if (raw < MIN_ZOOM) return MIN_ZOOM;
    if (raw > 2.5) return 2.5;
    return raw;
  }

  var invokeFn = null;
  var initialized = false;
  var modal = null;
  var titleEl = null;
  var stageEl = null;
  var canvasEl = null;
  var statusEl = null;
  var pageInput = null;
  var pageCountEl = null;
  var zoomLabelEl = null;
  var btnPrev = null;
  var btnNext = null;
  var btnZoomOut = null;
  var btnZoomIn = null;
  var btnFitWidth = null;
  var btnOpenExternal = null;
  var btnClose = null;

  var pdfDoc = null;
  var currentPath = null;
  var currentPage = 1;
  var currentZoom = 1;
  var renderTask = null;
  var openToken = 0;
  var returnFocus = null;

  function fileNameOf(path) {
    if (root.SpofOfflineCaps && typeof root.SpofOfflineCaps.fileName === "function") {
      return root.SpofOfflineCaps.fileName(path);
    }
    var s = String(path == null ? "" : path);
    return s.slice(Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\")) + 1);
  }

  function setStatus(message, isError) {
    if (!statusEl) return;
    statusEl.textContent = message || "";
    statusEl.hidden = !message;
    statusEl.classList.toggle("is-error", !!isError);
  }

  function updateToolbar() {
    var total = pdfDoc ? pdfDoc.numPages : 0;
    if (pageInput) {
      pageInput.value = total ? String(currentPage) : "";
      pageInput.max = total ? String(total) : "1";
      pageInput.disabled = !total;
    }
    if (pageCountEl) pageCountEl.textContent = total ? "/ " + total : "/ —";
    if (zoomLabelEl) zoomLabelEl.textContent = Math.round(currentZoom * 100) + "%";
    if (btnPrev) btnPrev.disabled = !total || currentPage <= 1;
    if (btnNext) btnNext.disabled = !total || currentPage >= total;
    if (btnZoomOut) btnZoomOut.disabled = !total || currentZoom <= MIN_ZOOM;
    if (btnZoomIn) btnZoomIn.disabled = !total || currentZoom >= MAX_ZOOM;
    if (btnFitWidth) btnFitWidth.disabled = !total;
  }

  function clearCanvas() {
    if (!canvasEl) return;
    canvasEl.width = 0;
    canvasEl.height = 0;
    canvasEl.style.width = "";
    canvasEl.style.height = "";
  }

  function cancelRender() {
    if (renderTask && typeof renderTask.cancel === "function") {
      try {
        renderTask.cancel();
      } catch (_) {}
    }
    renderTask = null;
  }

  async function destroyDoc() {
    cancelRender();
    var doc = pdfDoc;
    pdfDoc = null;
    if (doc && typeof doc.destroy === "function") {
      try {
        await doc.destroy();
      } catch (_) {}
    }
    clearCanvas();
    updateToolbar();
  }

  async function renderPage(token) {
    if (!pdfDoc || !canvasEl) return;
    cancelRender();
    currentPage = clampPage(currentPage, pdfDoc.numPages);
    updateToolbar();
    try {
      var page = await pdfDoc.getPage(currentPage);
      if (token !== openToken || !pdfDoc) return;
      var viewport = page.getViewport({ scale: currentZoom });
      var dpr = Math.min(root.devicePixelRatio || 1, 2);
      canvasEl.width = Math.max(1, Math.floor(viewport.width * dpr));
      canvasEl.height = Math.max(1, Math.floor(viewport.height * dpr));
      canvasEl.style.width = Math.floor(viewport.width) + "px";
      canvasEl.style.height = Math.floor(viewport.height) + "px";
      var ctx = canvasEl.getContext("2d");
      var task = page.render({
        canvasContext: ctx,
        viewport: viewport,
        transform: dpr !== 1 ? [dpr, 0, 0, dpr, 0, 0] : null,
      });
      renderTask = task;
      await task.promise;
      if (renderTask === task) renderTask = null;
      setStatus("", false);
    } catch (err) {
      if (err && err.name === "RenderingCancelledException") return;
      if (token === openToken) {
        setStatus("Não foi possível renderizar esta página: " + err, true);
      }
    }
  }

  async function fitToStageWidth() {
    if (!pdfDoc || !stageEl) return;
    var page = await pdfDoc.getPage(currentPage);
    var baseVp = page.getViewport({ scale: 1 });
    currentZoom = computeFitScale(stageEl.clientWidth, baseVp.width);
    await renderPage(openToken);
  }

  async function open(path, opener) {
    if (!modal || !modal.classList.contains("hidden")) return;
    if (document.querySelector(".modal:not(.hidden)")) return;
    if (!invokeFn) return;
    var lib = root.pdfjsLib;
    if (!lib) {
      alert("Leitor de PDF indisponível. Use 'Abrir no sistema'.");
      return;
    }

    currentPath = path;
    currentPage = 1;
    currentZoom = 1;
    returnFocus = opener || null;
    var token = ++openToken;

    if (titleEl) titleEl.textContent = fileNameOf(path) || "Documento PDF";
    clearCanvas();
    updateToolbar();
    setStatus("Carregando PDF...", false);
    modal.classList.remove("hidden");
    if (btnClose) btnClose.focus();

    try {
      var raw = await invokeFn("read_offline_pdf", { path: path });
      if (token !== openToken) return;
      var data = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
      var loadingTask = lib.getDocument({ data: data, isEvalSupported: false });
      var doc = await loadingTask.promise;
      if (token !== openToken) {
        if (typeof doc.destroy === "function") await doc.destroy();
        return;
      }
      pdfDoc = doc;
      if (stageEl && stageEl.clientWidth > 0) {
        await fitToStageWidth();
      } else {
        await renderPage(token);
      }
      if (stageEl) stageEl.scrollTop = 0;
    } catch (err) {
      if (token !== openToken) return;
      setStatus("Não foi possível abrir o PDF: " + err, true);
    }
  }

  function close() {
    if (!modal || modal.classList.contains("hidden")) return;
    openToken++;
    modal.classList.add("hidden");
    currentPath = null;
    destroyDoc();
    var target = returnFocus;
    returnFocus = null;
    if (target && target.isConnected && typeof target.focus === "function") target.focus();
  }

  function init(opts) {
    invokeFn = opts && opts.invoke ? opts.invoke : null;
    if (root.pdfjsLib && root.pdfjsLib.GlobalWorkerOptions) {
      root.pdfjsLib.GlobalWorkerOptions.workerSrc = "vendor/pdf.worker.min.js";
    }
    if (initialized || typeof document === "undefined") return;
    initialized = true;

    modal = document.getElementById("pdf-viewer-modal");
    if (!modal) return;
    titleEl = document.getElementById("pdf-viewer-title");
    stageEl = document.getElementById("pdf-viewer-stage");
    canvasEl = document.getElementById("pdf-viewer-canvas");
    statusEl = document.getElementById("pdf-viewer-status");
    pageInput = document.getElementById("pdf-page-input");
    pageCountEl = document.getElementById("pdf-page-count");
    zoomLabelEl = document.getElementById("pdf-zoom-label");
    btnPrev = document.getElementById("btn-pdf-prev");
    btnNext = document.getElementById("btn-pdf-next");
    btnZoomOut = document.getElementById("btn-pdf-zoom-out");
    btnZoomIn = document.getElementById("btn-pdf-zoom-in");
    btnFitWidth = document.getElementById("btn-pdf-fit-width");
    btnOpenExternal = document.getElementById("btn-pdf-open-external");
    btnClose = document.getElementById("btn-close-pdf-viewer");

    modal.addEventListener("mousedown", function (e) {
      if (e.target === modal) close();
    });
    if (btnClose) btnClose.addEventListener("click", close);
    if (btnOpenExternal) {
      btnOpenExternal.addEventListener("click", async function () {
        if (!currentPath || !invokeFn) return;
        try {
          await invokeFn("open_target", { target: currentPath });
        } catch (err) {
          alert("Erro ao abrir no sistema: " + err);
        }
      });
    }
    if (btnPrev) {
      btnPrev.addEventListener("click", function () {
        if (!pdfDoc || currentPage <= 1) return;
        currentPage = clampPage(currentPage - 1, pdfDoc.numPages);
        if (stageEl) stageEl.scrollTop = 0;
        renderPage(openToken);
      });
    }
    if (btnNext) {
      btnNext.addEventListener("click", function () {
        if (!pdfDoc || currentPage >= pdfDoc.numPages) return;
        currentPage = clampPage(currentPage + 1, pdfDoc.numPages);
        if (stageEl) stageEl.scrollTop = 0;
        renderPage(openToken);
      });
    }
    if (pageInput) {
      pageInput.addEventListener("change", function () {
        if (!pdfDoc) return;
        currentPage = clampPage(pageInput.value, pdfDoc.numPages);
        if (stageEl) stageEl.scrollTop = 0;
        renderPage(openToken);
      });
    }
    if (btnZoomOut) {
      btnZoomOut.addEventListener("click", function () {
        if (!pdfDoc) return;
        currentZoom = stepZoom(currentZoom, -1);
        renderPage(openToken);
      });
    }
    if (btnZoomIn) {
      btnZoomIn.addEventListener("click", function () {
        if (!pdfDoc) return;
        currentZoom = stepZoom(currentZoom, 1);
        renderPage(openToken);
      });
    }
    if (btnFitWidth) {
      btnFitWidth.addEventListener("click", function () {
        fitToStageWidth();
      });
    }

    document.addEventListener("keydown", function (e) {
      if (!modal || modal.classList.contains("hidden")) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
        return;
      }
      if (document.activeElement === pageInput) {
        if (e.key === "Enter" && pdfDoc) {
          currentPage = clampPage(pageInput.value, pdfDoc.numPages);
          renderPage(openToken);
        }
        return;
      }
      if (!pdfDoc) return;
      if (e.key === "ArrowLeft" || e.key === "PageUp") {
        if (currentPage > 1) {
          e.preventDefault();
          currentPage = clampPage(currentPage - 1, pdfDoc.numPages);
          if (stageEl) stageEl.scrollTop = 0;
          renderPage(openToken);
        }
      } else if (e.key === "ArrowRight" || e.key === "PageDown") {
        if (currentPage < pdfDoc.numPages) {
          e.preventDefault();
          currentPage = clampPage(currentPage + 1, pdfDoc.numPages);
          if (stageEl) stageEl.scrollTop = 0;
          renderPage(openToken);
        }
      } else if (e.key === "+" || e.key === "=") {
        e.preventDefault();
        currentZoom = stepZoom(currentZoom, 1);
        renderPage(openToken);
      } else if (e.key === "-") {
        e.preventDefault();
        currentZoom = stepZoom(currentZoom, -1);
        renderPage(openToken);
      }
    });
  }

  var api = {
    clampPage: clampPage,
    stepZoom: stepZoom,
    computeFitScale: computeFitScale,
    init: init,
    open: open,
    close: close,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.SpofPdfViewer = api;
})(typeof window !== "undefined" ? window : typeof globalThis !== "undefined" ? globalThis : this);
