(() => {
  if (typeof window === "undefined" || typeof document === "undefined") return;
  if (window.top !== window.self) return;
  if (
    !window.__GENIO_POPUP_TEST_MODE__ &&
    !/(^|\.)(ioe\.vn|go\.vn|vtconline\.vn)$/i.test(location.hostname)
  ) {
    return;
  }
  if (window.__genioPopup && typeof window.__genioPopup.setState === "function") return;

  const PAIR_COLORS = [
    "#38D9B8",
    "#55C7E8",
    "#8B9DFF",
    "#F0B85A",
    "#F47684",
    "#5ED4C8"
  ];
  const OPACITY_LEVELS = [1.0, 0.92, 0.80];
  const FONT_SCALES = [1.0, 1.12, 0.92];

  const CSS = `
    :host { all: initial; }
    *, *::before, *::after { box-sizing: border-box; }
    .g-wrap {
      --g-scale: 1;
      --g-bg: #090D12;
      --g-surface-1: #111923;
      --g-surface-2: #172230;
      --g-surface-3: #1E2C3E;
      --g-border: #243447;
      --g-text: #F1F5FA;
      --g-text-sec: #9EB0C6;
      --g-text-muted: #62748A;
      --g-accent: #38D9B8;
      --g-accent-sec: #8B9DFF;
      --g-success: #3CD08C;
      --g-warning: #F0B85A;
      --g-danger: #F47684;
      position: fixed;
      top: 14px;
      right: 14px;
      z-index: 2147483647;
      width: 404px;
      max-width: calc(100vw - 24px);
      max-height: calc(100vh - 28px);
      display: flex;
      flex-direction: column;
      font-family: Inter, "Noto Sans", system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      color: var(--g-text);
      background: var(--g-bg);
      border: 1px solid var(--g-border);
      border-radius: 14px;
      box-shadow: 0 16px 36px rgba(0, 0, 0, 0.52);
      overflow: hidden;
      user-select: none;
      transition: opacity 130ms ease, transform 140ms ease;
    }
    .g-wrap.wide { width: 484px; }
    .g-wrap.mini {
      width: auto;
      min-width: 224px;
      border-radius: 999px;
    }
    .g-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      min-height: 46px;
      padding: 8px 13px;
      background: var(--g-surface-1);
      border-bottom: 1px solid var(--g-border);
      cursor: grab;
      touch-action: none;
      flex-shrink: 0;
    }
    .g-wrap.mini .g-head {
      border-bottom: none;
      padding: 6px 13px;
    }
    .g-head.dragging { cursor: grabbing; }
    .g-brand {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }
    .g-dot {
      width: 9px;
      height: 9px;
      border-radius: 50%;
      flex-shrink: 0;
      background: var(--g-success);
    }
    .g-dot.solving { background: var(--g-accent); }
    .g-dot.error { background: var(--g-danger); }
    .g-title {
      font-size: 13px;
      font-weight: 700;
      color: var(--g-text);
      letter-spacing: 0.1px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .g-pill {
      font-size: 11px;
      font-weight: 700;
      padding: 2px 9px;
      border-radius: 999px;
      background: rgba(56, 217, 184, 0.14);
      color: var(--g-accent);
      border: 1px solid rgba(56, 217, 184, 0.38);
      white-space: nowrap;
      flex-shrink: 0;
    }
    .g-pill.ready {
      background: rgba(60, 208, 140, 0.14);
      color: var(--g-success);
      border-color: rgba(60, 208, 140, 0.38);
    }
    .g-pill.warn {
      background: rgba(240, 184, 90, 0.14);
      color: var(--g-warning);
      border-color: rgba(240, 184, 90, 0.42);
    }
    .g-pill.error {
      background: rgba(244, 118, 132, 0.14);
      color: var(--g-danger);
      border-color: rgba(244, 118, 132, 0.38);
    }
    .g-actions {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }
    .g-btn {
      border: 1px solid var(--g-border);
      background: var(--g-surface-2);
      color: var(--g-text);
      border-radius: 8px;
      font-size: 11px;
      font-weight: 600;
      padding: 4px 8px;
      cursor: pointer;
      transition: background 100ms ease, border-color 100ms ease;
    }
    .g-btn:hover {
      border-color: var(--g-accent);
      background: var(--g-surface-3);
    }
    .g-btn:focus-visible {
      outline: 2px solid var(--g-accent);
      outline-offset: 1px;
    }
    .g-btn.active {
      border-color: var(--g-accent);
      background: rgba(56, 217, 184, 0.18);
      color: var(--g-accent);
    }
    .g-prog-track {
      height: 3px;
      width: 100%;
      background: var(--g-surface-2);
      overflow: hidden;
      flex-shrink: 0;
    }
    .g-prog-fill {
      height: 100%;
      width: 0%;
      background: var(--g-accent);
      transition: width 150ms ease;
    }
    .g-prog-fill.ready { background: var(--g-success); }
    .g-sub {
      padding: 7px 13px;
      font-size: 11.5px;
      color: var(--g-text-sec);
      background: var(--g-bg);
      border-bottom: 1px solid var(--g-border);
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 8px;
      flex-shrink: 0;
    }
    .g-sub-actions {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-shrink: 0;
    }
    .g-passage-btn {
      border: 1px solid rgba(56, 217, 184, 0.42);
      background: rgba(56, 217, 184, 0.12);
      color: var(--g-accent);
      border-radius: 999px;
      font-size: 10.5px;
      font-weight: 600;
      padding: 2px 9px;
      cursor: pointer;
      white-space: nowrap;
    }
    .g-passage-btn.active {
      background: rgba(56, 217, 184, 0.24);
      border-color: var(--g-accent);
      color: var(--g-text);
    }
    .g-passage-box {
      padding: 9px 13px;
      max-height: 145px;
      overflow-y: auto;
      background: var(--g-surface-2);
      border-left: 3px solid var(--g-accent);
      border-bottom: 1px solid var(--g-border);
      font-size: calc(11.5px * var(--g-scale));
      color: var(--g-text-sec);
      line-height: 1.48;
      white-space: pre-wrap;
      user-select: text;
      flex-shrink: 0;
    }
    .g-search-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 7px 11px;
      background: var(--g-surface-1);
      border-bottom: 1px solid var(--g-border);
      flex-shrink: 0;
    }
    .g-search-in {
      flex: 1 1 auto;
      min-width: 0;
      border: 1px solid var(--g-border);
      background: var(--g-surface-2);
      color: var(--g-text);
      border-radius: 8px;
      font-size: 11.5px;
      padding: 5.5px 9px;
      outline: none;
    }
    .g-search-in:focus {
      border-color: var(--g-accent);
    }
    .g-search-in::placeholder {
      color: var(--g-text-muted);
    }
    .g-filter-btn {
      border: 1px solid rgba(240, 184, 90, 0.45);
      background: rgba(240, 184, 90, 0.12);
      color: var(--g-warning);
      border-radius: 999px;
      font-size: 10.5px;
      font-weight: 600;
      padding: 2px 9px;
      cursor: pointer;
      white-space: nowrap;
    }
    .g-filter-btn.active {
      background: rgba(240, 184, 90, 0.24);
      border-color: var(--g-warning);
      color: var(--g-text);
    }
    .g-nav {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
      padding: 6px 11px;
      border-bottom: 1px solid var(--g-border);
      background: var(--g-surface-1);
      flex-shrink: 0;
    }
    .g-nav-btn {
      border: 1px solid var(--g-border);
      background: var(--g-surface-2);
      color: var(--g-text-sec);
      border-radius: 7px;
      font-size: 11px;
      font-weight: 700;
      min-width: 25px;
      padding: 2.5px 6px;
      cursor: pointer;
    }
    .g-nav-btn:hover { border-color: var(--g-accent); color: var(--g-text); }
    .g-nav-btn.done {
      border-color: rgba(60, 208, 140, 0.45);
      color: var(--g-success);
      background: rgba(60, 208, 140, 0.11);
    }
    .g-nav-btn.solving {
      border-color: rgba(56, 217, 184, 0.45);
      color: var(--g-accent);
    }
    .g-nav-btn.warn {
      border-color: rgba(240, 184, 90, 0.48);
      color: var(--g-warning);
      background: rgba(240, 184, 90, 0.11);
    }
    .g-body {
      flex: 1 1 auto;
      overflow-y: auto;
      padding: 11px;
      display: flex;
      flex-direction: column;
      gap: 9px;
      user-select: text;
    }
    .g-body::-webkit-scrollbar { width: 6px; }
    .g-body::-webkit-scrollbar-thumb {
      background: var(--g-border);
      border-radius: 999px;
    }
    .g-item {
      background: var(--g-surface-1);
      border: 1px solid var(--g-border);
      border-left: 3px solid var(--g-border);
      border-radius: 11px;
      padding: 10px 12px;
      transition: border-color 120ms ease;
    }
    .g-item.valid-card { border-left-color: var(--g-success); }
    .g-item.warn-card { border-left-color: var(--g-warning); }
    .g-item.pending-card { border-left-color: var(--g-accent); }
    .g-item:hover { border-color: rgba(56, 217, 184, 0.52); }
    .g-item.flash { border-color: var(--g-accent); }
    .g-item.hidden { display: none; }
    .g-item-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      margin-bottom: 6px;
    }
    .g-item-tags {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }
    .g-idx {
      font-size: 11px;
      font-weight: 700;
      color: var(--g-accent);
      background: rgba(56, 217, 184, 0.14);
      border: 1px solid rgba(56, 217, 184, 0.32);
      padding: 1.5px 8px;
      border-radius: 7px;
    }
    .g-type-tag {
      font-size: 10.5px;
      font-weight: 600;
      color: var(--g-accent-sec);
      background: rgba(139, 157, 255, 0.14);
      border: 1px solid rgba(139, 157, 255, 0.32);
      padding: 1.5px 8px;
      border-radius: 999px;
    }
    .g-desc {
      margin: 4px 0 6px;
      padding: 5px 9px;
      border-left: 2px solid rgba(56, 217, 184, 0.50);
      background: var(--g-surface-2);
      border-radius: 0 7px 7px 0;
      font-size: calc(11.5px * var(--g-scale));
      color: var(--g-text-sec);
      line-height: 1.42;
      word-break: break-word;
    }
    .g-q {
      font-size: calc(12.5px * var(--g-scale));
      color: var(--g-text);
      line-height: 1.48;
      word-break: break-word;
    }
    .g-ul {
      text-decoration: underline;
      text-decoration-color: var(--g-accent);
      text-decoration-thickness: 2px;
      text-underline-offset: 2px;
      color: var(--g-accent);
      font-weight: 700;
    }
    .g-blank {
      display: inline-block;
      padding: 0 5px;
      margin: 0 2px;
      border-radius: 4px;
      border: 1px dashed rgba(56, 217, 184, 0.65);
      background: rgba(56, 217, 184, 0.11);
      color: var(--g-accent);
      font-weight: 700;
    }
    .g-ans {
      margin-top: 8px;
      font-size: calc(13.5px * var(--g-scale));
      font-weight: 700;
      color: var(--g-success);
      background: rgba(60, 208, 140, 0.12);
      border: 1px solid rgba(60, 208, 140, 0.42);
      border-radius: 9px;
      padding: 7px 11px;
      word-break: break-word;
      user-select: text;
    }
    .g-ans.warn {
      color: var(--g-warning);
      background: rgba(240, 184, 90, 0.12);
      border-color: rgba(240, 184, 90, 0.44);
    }
    .g-ans.pending {
      color: var(--g-accent);
      background: rgba(56, 217, 184, 0.10);
      border-color: rgba(56, 217, 184, 0.36);
    }
    .g-pairs {
      margin-top: 8px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }
    .g-pair-row {
      display: grid;
      grid-template-columns: minmax(0, 1fr) 26px minmax(0, 1fr);
      align-items: center;
      gap: 6px;
      cursor: pointer;
    }
    .g-pair-box {
      font-size: calc(12px * var(--g-scale));
      font-weight: 600;
      padding: 6px 8px;
      border-radius: 8px;
      background: var(--g-surface-2);
      border: 1px solid var(--g-border);
      color: var(--g-text);
      word-break: break-word;
      display: flex;
      align-items: center;
      gap: 6px;
    }
    .g-pair-num {
      font-size: 10px;
      font-weight: 800;
      width: 17px;
      height: 17px;
      border-radius: 999px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      color: #0B0F14;
      flex-shrink: 0;
    }
    .g-pair-arrow {
      text-align: center;
      font-size: 13px;
      font-weight: 700;
    }
    .g-media-row {
      margin-top: 7px;
      display: flex;
      flex-direction: column;
      gap: 5px;
    }
    .g-media-controls {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }
    .g-audio-el {
      width: 100%;
      height: 30px;
    }
    .g-img-el {
      max-width: 100%;
      max-height: 140px;
      border-radius: 8px;
      border: 1px solid var(--g-border);
      object-fit: contain;
      background: var(--g-surface-2);
    }
    .g-note {
      margin-top: 6px;
      font-size: calc(11.5px * var(--g-scale));
      color: var(--g-text-sec);
      line-height: 1.4;
      word-break: break-word;
    }
    .g-warn {
      margin-top: 5px;
      font-size: calc(11px * var(--g-scale));
      color: var(--g-warning);
      line-height: 1.35;
      word-break: break-word;
    }
    .g-empty {
      background: var(--g-surface-1);
      border: 1px solid var(--g-border);
      border-radius: 10px;
      padding: 12px;
      font-size: 12px;
      color: var(--g-text-sec);
    }
    .g-toast {
      position: sticky;
      bottom: 6px;
      align-self: center;
      background: var(--g-success);
      color: #0B0F14;
      font-size: 11px;
      font-weight: 700;
      padding: 4px 12px;
      border-radius: 999px;
      pointer-events: none;
      opacity: 0;
      transform: translateY(4px);
      transition: opacity 130ms ease, transform 130ms ease;
    }
    .g-toast.show {
      opacity: 1;
      transform: translateY(0);
    }
    @media (prefers-reduced-motion: reduce) {
      .g-wrap, .g-btn, .g-prog-fill, .g-item, .g-toast {
        transition: none !important;
      }
    }
  `;

  let host = null;
  let shadow = null;
  let wrap = null;
  let headEl = null;
  let dot = null;
  let titleEl = null;
  let badgeEl = null;
  let wideBtn = null;
  let fontBtn = null;
  let opBtn = null;
  let copyAllBtn = null;
  let toggleBtn = null;
  let progTrack = null;
  let progFill = null;
  let subEl = null;
  let subTextEl = null;
  let passageBtn = null;
  let passageBox = null;
  let filterBtn = null;
  let searchRow = null;
  let searchInput = null;
  let searchClearBtn = null;
  let navEl = null;
  let bodyEl = null;
  let emptyEl = null;
  let toastEl = null;
  let toastTimer = null;

  const cardMap = new Map();
  const navMap = new Map();

  let currentState = normalizeState(
    window.__genioPendingState || {
      exam_key: "",
      status: "listening",
      title: "Minato IOE",
      subtitle: "Đang tự lắng nghe IOE — vào bài thi để tự giải",
      shared_passage: "",
      progress_pct: 0,
      items: []
    }
  );
  let minimized = currentState.status === "listening";
  let lastExamKey = currentState.exam_key;
  let opacityIdx = 0;
  let fontIdx = 0;
  let wideMode = false;
  let onlyReviewFilter = false;
  let passageExpanded = false;
  let searchQuery = "";
  let lastRenderedStateSig = "";
  let lastHeaderSig = "";
  let lastSubSig = "";
  let pendingRaf = null;
  let renderCount = 0;

  function isSafeMediaUrl(raw) {
    if (typeof raw !== "string" || !raw.trim()) return false;
    try {
      const parsed = new URL(raw.trim());
      return parsed.protocol === "https:" || parsed.protocol === "http:";
    } catch (_) {
      return false;
    }
  }

  function itemKey(it) {
    if (it && typeof it.question_id === "string" && it.question_id.trim()) {
      return `qid:${it.question_id.trim()}`;
    }
    return `idx:${it && typeof it.index === "number" ? it.index : 0}`;
  }

  function normalizeState(raw) {
    const src = raw && typeof raw === "object" ? raw : {};
    const items = Array.isArray(src.items)
      ? src.items.map((it, idx) => {
          const obj = it && typeof it === "object" ? it : {};
          const pairs = Array.isArray(obj.pairs)
            ? obj.pairs.map((pr) => ({
                left: String((pr && pr.left) || ""),
                right: String((pr && pr.right) || "")
              }))
            : [];
          return {
            question_id: typeof obj.question_id === "string" ? obj.question_id : "",
            index: typeof obj.index === "number" ? obj.index : idx + 1,
            prompt: String(obj.prompt || ""),
            answer: String(obj.answer || ""),
            note: String(obj.note || ""),
            warning: String(obj.warning || ""),
            valid: Boolean(obj.valid),
            kind_label: String(obj.kind_label || ""),
            description: String(obj.description || ""),
            pairs,
            audio_url: isSafeMediaUrl(obj.audio_url) ? String(obj.audio_url).trim() : null,
            image_url: isSafeMediaUrl(obj.image_url) ? String(obj.image_url).trim() : null
          };
        })
      : [];
    return {
      exam_key: String(src.exam_key || ""),
      status: String(src.status || "listening"),
      title: String(src.title || "Minato IOE"),
      subtitle: String(src.subtitle || ""),
      shared_passage: String(src.shared_passage || ""),
      progress_pct: typeof src.progress_pct === "number" ? src.progress_pct : 0,
      items
    };
  }

  function computeItemSig(it, isPending) {
    return JSON.stringify([
      it.index,
      it.prompt,
      it.answer,
      it.note,
      it.warning,
      it.valid,
      it.kind_label,
      it.description,
      it.pairs,
      it.audio_url,
      it.image_url,
      isPending
    ]);
  }

  function computeFullSig(st) {
    return JSON.stringify([
      st.exam_key,
      st.status,
      st.title,
      st.subtitle,
      st.shared_passage,
      st.progress_pct,
      st.items,
      minimized,
      wideMode,
      onlyReviewFilter,
      passageExpanded,
      searchQuery
    ]);
  }

  function showToast(msg) {
    if (!toastEl) return;
    toastEl.textContent = msg;
    toastEl.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      if (toastEl) toastEl.classList.remove("show");
    }, 1200);
  }

  function copyText(txt, btn, toastMsg) {
    const done = () => {
      showToast(toastMsg || "Đã copy");
      if (!btn) return;
      const old = btn.textContent;
      btn.textContent = "✓";
      setTimeout(() => {
        btn.textContent = old;
      }, 850);
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(txt).then(done).catch(() => fallbackCopy(txt, done));
    } else {
      fallbackCopy(txt, done);
    }
  }

  function fallbackCopy(txt, done) {
    try {
      const ta = document.createElement("textarea");
      ta.value = txt;
      ta.style.position = "fixed";
      ta.style.left = "-9999px";
      document.body.appendChild(ta);
      ta.select();
      if (typeof document.execCommand === "function") {
        document.execCommand("copy");
      }
      ta.remove();
      done();
    } catch (_) {}
  }

  function setRichQuestionText(parent, rawText) {
    parent.textContent = "";
    const text = String(rawText || "");
    const parts = text.split(/(【[^】]+】|_{3,}|\*+)/g);
    for (const part of parts) {
      if (!part) continue;
      if (part.startsWith("【") && part.endsWith("】") && part.length > 2) {
        const ul = document.createElement("span");
        ul.className = "g-ul";
        ul.textContent = part.slice(1, -1);
        parent.appendChild(ul);
      } else if (/^\*+$/.test(part) || /^_{3,}$/.test(part)) {
        const bl = document.createElement("span");
        bl.className = "g-blank";
        bl.textContent = "___";
        parent.appendChild(bl);
      } else {
        parent.appendChild(document.createTextNode(part));
      }
    }
  }

  function clampWrapToViewport() {
    if (!wrap || !wrap.style.left) return;
    const vw = window.innerWidth || 1024;
    const vh = window.innerHeight || 768;
    const w = wrap.offsetWidth || 360;
    const left = parseFloat(wrap.style.left) || 12;
    const top = parseFloat(wrap.style.top) || 12;
    const maxX = Math.max(8, vw - w - 8);
    const maxY = Math.max(8, vh - 48);
    wrap.style.left = `${Math.min(maxX, Math.max(8, left))}px`;
    wrap.style.top = `${Math.min(maxY, Math.max(8, top))}px`;
  }

  function getMountRoot() {
    return document.fullscreenElement || document.documentElement || document.body;
  }

  function onFullscreenChange() {
    if (host) {
      const root = getMountRoot();
      if (root && host.parentNode !== root) {
        root.appendChild(host);
      }
    }
  }

  function onViewportResize() {
    clampWrapToViewport();
  }

  function handleBodyClick(e) {
    const btn = e.target && e.target.closest ? e.target.closest("[data-genio-action]") : null;
    if (!btn) return;
    const action = btn.getAttribute("data-genio-action");
    const key = btn.getAttribute("data-genio-key");
    const record = cardMap.get(key);
    if (!record) return;
    const it = record.item;

    if (action === "copy-item") {
      const hasPairs = it.pairs.length > 0;
      const payload = hasPairs
        ? it.pairs.map((pr, i) => `${i + 1}. ${pr.left} -> ${pr.right}`).join("\n")
        : it.answer;
      if (payload) {
        copyText(payload, btn, `Đã copy Câu ${it.index}`);
      }
    } else if (action === "copy-pair") {
      const pairIdx = Number(btn.getAttribute("data-pair-idx"));
      const pr = it.pairs[pairIdx];
      if (pr) {
        copyText(`${pr.left} -> ${pr.right}`, null, "Đã copy cặp nối");
      }
    } else if (action === "toggle-audio" && it.audio_url) {
      if (!record.audioEl) {
        const audio = document.createElement("audio");
        audio.className = "g-audio-el";
        audio.controls = true;
        audio.src = it.audio_url;
        record.mediaWrap.appendChild(audio);
        record.audioEl = audio;
        btn.textContent = "Ẩn audio";
        if (typeof audio.play === "function") {
          const p = audio.play();
          if (p && typeof p.catch === "function") p.catch(() => {});
        }
      } else {
        if (typeof record.audioEl.pause === "function") record.audioEl.pause();
        record.audioEl.removeAttribute("src");
        record.audioEl.remove();
        record.audioEl = null;
        btn.textContent = "Nghe audio";
      }
    } else if (action === "toggle-image" && it.image_url) {
      if (!record.imgEl) {
        const img = document.createElement("img");
        img.className = "g-img-el";
        img.alt = `Question ${it.index}`;
        img.src = it.image_url;
        record.mediaWrap.appendChild(img);
        record.imgEl = img;
        btn.textContent = "Ẩn ảnh";
      } else {
        record.imgEl.removeAttribute("src");
        record.imgEl.remove();
        record.imgEl = null;
        btn.textContent = "Xem ảnh";
      }
    }
  }

  function handleNavClick(e) {
    const btn = e.target && e.target.closest ? e.target.closest("[data-genio-nav]") : null;
    if (!btn) return;
    const key = btn.getAttribute("data-genio-nav");
    const rec = cardMap.get(key);
    if (!rec) return;
    let needRefresh = false;
    if (onlyReviewFilter && rec.item.valid) {
      onlyReviewFilter = false;
      needRefresh = true;
    }
    if (searchQuery) {
      searchQuery = "";
      if (searchInput) searchInput.value = "";
      needRefresh = true;
    }
    if (needRefresh) {
      renderNow(true);
    }
    if (typeof rec.el.scrollIntoView === "function") {
      rec.el.scrollIntoView({ block: "nearest" });
    }
    rec.el.classList.add("flash");
    setTimeout(() => rec.el.classList.remove("flash"), 700);
  }

  function ensureMounted() {
    const mountRoot = getMountRoot();
    if (!mountRoot) return false;
    if (host && host.parentNode === mountRoot) return true;
    if (host && host.parentNode !== mountRoot) {
      mountRoot.appendChild(host);
      return true;
    }

    host = document.createElement("div");
    host.id = "__genio_root_host";
    host.setAttribute("tabindex", "-1");
    shadow = host.attachShadow({ mode: "open" });

    const style = document.createElement("style");
    style.textContent = CSS;
    shadow.appendChild(style);

    wrap = document.createElement("div");
    wrap.className = "g-wrap";

    for (const ev of [
      "mousedown",
      "pointerdown",
      "mouseup",
      "pointerup",
      "click",
      "wheel",
      "keydown",
      "keyup",
      "keypress"
    ]) {
      wrap.addEventListener(ev, (e) => e.stopPropagation(), { passive: ev === "wheel" });
    }

    headEl = document.createElement("div");
    headEl.className = "g-head";

    const brand = document.createElement("div");
    brand.className = "g-brand";
    dot = document.createElement("span");
    dot.className = "g-dot";
    titleEl = document.createElement("span");
    titleEl.className = "g-title";
    titleEl.textContent = "Minato IOE";
    badgeEl = document.createElement("span");
    badgeEl.className = "g-pill";
    brand.appendChild(dot);
    brand.appendChild(titleEl);
    brand.appendChild(badgeEl);

    const actions = document.createElement("div");
    actions.className = "g-actions";

    wideBtn = document.createElement("button");
    wideBtn.className = "g-btn";
    wideBtn.type = "button";
    wideBtn.textContent = "⬌";
    wideBtn.title = "Mở rộng / Thu gọn chiều rộng";
    wideBtn.addEventListener("click", () => {
      wideMode = !wideMode;
      wideBtn.classList.toggle("active", wideMode);
      renderNow(true);
      clampWrapToViewport();
    });

    fontBtn = document.createElement("button");
    fontBtn.className = "g-btn";
    fontBtn.type = "button";
    fontBtn.textContent = "Aa";
    fontBtn.title = "Đổi cỡ chữ";
    fontBtn.addEventListener("click", () => {
      fontIdx = (fontIdx + 1) % FONT_SCALES.length;
      wrap.style.setProperty("--g-scale", String(FONT_SCALES[fontIdx]));
    });

    opBtn = document.createElement("button");
    opBtn.className = "g-btn";
    opBtn.type = "button";
    opBtn.textContent = "◐";
    opBtn.title = "Đổi độ mờ nhẹ";
    opBtn.addEventListener("click", () => {
      opacityIdx = (opacityIdx + 1) % OPACITY_LEVELS.length;
      wrap.style.opacity = String(OPACITY_LEVELS[opacityIdx]);
    });

    copyAllBtn = document.createElement("button");
    copyAllBtn.className = "g-btn";
    copyAllBtn.type = "button";
    copyAllBtn.textContent = "Copy";
    copyAllBtn.title = "Copy tất cả đáp án";
    copyAllBtn.addEventListener("click", () => {
      const lines = currentState.items
        .map((it) => {
          if (it.pairs.length > 0) {
            const p = it.pairs.map((pr) => `${pr.left} -> ${pr.right}`).join(" | ");
            return `${it.index}. ${p}`;
          }
          return `${it.index}. ${it.answer || ""}`;
        })
        .join("\n");
      if (lines) copyText(lines, copyAllBtn, "Đã copy toàn bộ đáp án");
    });

    toggleBtn = document.createElement("button");
    toggleBtn.className = "g-btn";
    toggleBtn.type = "button";
    toggleBtn.textContent = "—";
    toggleBtn.title = "Thu gọn / Mở rộng";
    toggleBtn.addEventListener("click", () => {
      minimized = !minimized;
      renderNow(true);
      clampWrapToViewport();
    });

    actions.appendChild(wideBtn);
    actions.appendChild(fontBtn);
    actions.appendChild(opBtn);
    actions.appendChild(copyAllBtn);
    actions.appendChild(toggleBtn);
    headEl.appendChild(brand);
    headEl.appendChild(actions);

    // Pointer Events drag with Pointer Capture (no global window listeners)
    let activePointerId = null;
    let startX = 0;
    let startY = 0;
    let origLeft = 0;
    let origTop = 0;

    headEl.addEventListener("pointerdown", (e) => {
      if (e.target && e.target.closest && e.target.closest("button")) return;
      activePointerId = e.pointerId;
      const rect = wrap.getBoundingClientRect();
      startX = e.clientX;
      startY = e.clientY;
      origLeft = rect.left;
      origTop = rect.top;
      wrap.style.right = "auto";
      wrap.style.left = `${origLeft}px`;
      wrap.style.top = `${origTop}px`;
      headEl.classList.add("dragging");
      if (typeof headEl.setPointerCapture === "function") {
        try {
          headEl.setPointerCapture(e.pointerId);
        } catch (_) {}
      }
    });

    headEl.addEventListener("pointermove", (e) => {
      if (activePointerId !== e.pointerId || !wrap) return;
      const dx = e.clientX - startX;
      const dy = e.clientY - startY;
      const maxX = Math.max(8, (window.innerWidth || 1024) - (wrap.offsetWidth || 360) - 8);
      const maxY = Math.max(8, (window.innerHeight || 768) - 48);
      wrap.style.left = `${Math.min(maxX, Math.max(8, origLeft + dx))}px`;
      wrap.style.top = `${Math.min(maxY, Math.max(8, origTop + dy))}px`;
    });

    const endDrag = (e) => {
      if (activePointerId !== e.pointerId) return;
      activePointerId = null;
      headEl.classList.remove("dragging");
      if (typeof headEl.releasePointerCapture === "function") {
        try {
          headEl.releasePointerCapture(e.pointerId);
        } catch (_) {}
      }
    };
    headEl.addEventListener("pointerup", endDrag);
    headEl.addEventListener("pointercancel", endDrag);

    progTrack = document.createElement("div");
    progTrack.className = "g-prog-track";
    progFill = document.createElement("div");
    progFill.className = "g-prog-fill";
    progTrack.appendChild(progFill);

    subEl = document.createElement("div");
    subEl.className = "g-sub";
    subTextEl = document.createElement("span");
    const subActions = document.createElement("div");
    subActions.className = "g-sub-actions";

    passageBtn = document.createElement("button");
    passageBtn.type = "button";
    passageBtn.className = "g-passage-btn";
    passageBtn.style.display = "none";
    passageBtn.addEventListener("click", () => {
      passageExpanded = !passageExpanded;
      renderNow(true);
    });

    filterBtn = document.createElement("button");
    filterBtn.type = "button";
    filterBtn.className = "g-filter-btn";
    filterBtn.style.display = "none";
    filterBtn.addEventListener("click", () => {
      onlyReviewFilter = !onlyReviewFilter;
      renderNow(true);
    });
    subActions.appendChild(passageBtn);
    subActions.appendChild(filterBtn);
    subEl.appendChild(subTextEl);
    subEl.appendChild(subActions);

    passageBox = document.createElement("div");
    passageBox.className = "g-passage-box";
    passageBox.style.display = "none";

    searchRow = document.createElement("div");
    searchRow.className = "g-search-row";
    searchRow.style.display = "none";
    searchInput = document.createElement("input");
    searchInput.type = "text";
    searchInput.className = "g-search-in";
    searchInput.placeholder = "Tìm nhanh câu hỏi / từ khóa...";
    searchInput.addEventListener("input", () => {
      searchQuery = String(searchInput.value || "").trim().toLowerCase();
      renderNow(true);
    });
    searchClearBtn = document.createElement("button");
    searchClearBtn.type = "button";
    searchClearBtn.className = "g-btn";
    searchClearBtn.textContent = "×";
    searchClearBtn.title = "Xóa từ khóa tìm kiếm";
    searchClearBtn.style.display = "none";
    searchClearBtn.addEventListener("click", () => {
      searchQuery = "";
      searchInput.value = "";
      renderNow(true);
    });
    searchRow.appendChild(searchInput);
    searchRow.appendChild(searchClearBtn);

    navEl = document.createElement("div");
    navEl.className = "g-nav";
    navEl.addEventListener("click", handleNavClick);

    bodyEl = document.createElement("div");
    bodyEl.className = "g-body";
    bodyEl.addEventListener("click", handleBodyClick);

    emptyEl = document.createElement("div");
    emptyEl.className = "g-empty";
    emptyEl.style.display = "none";
    bodyEl.appendChild(emptyEl);

    toastEl = document.createElement("div");
    toastEl.className = "g-toast";

    wrap.appendChild(headEl);
    wrap.appendChild(progTrack);
    wrap.appendChild(subEl);
    wrap.appendChild(passageBox);
    wrap.appendChild(searchRow);
    wrap.appendChild(navEl);
    wrap.appendChild(bodyEl);
    wrap.appendChild(toastEl);
    shadow.appendChild(wrap);
    mountRoot.appendChild(host);
    return true;
  }

  function updateHeaderAndProgress(st, solvedCount, validCount, totalCount, pct) {
    const headerSig = JSON.stringify([
      st.status,
      st.title,
      solvedCount,
      validCount,
      totalCount,
      pct,
      minimized,
      wideMode,
      searchQuery
    ]);
    if (headerSig === lastHeaderSig) return;
    lastHeaderSig = headerSig;

    const allFailed = st.status === "ready" && totalCount > 0 && validCount === 0;
    dot.className =
      "g-dot" +
      (st.status === "solving"
        ? " solving"
        : st.status === "error" || allFailed
          ? " error"
          : "");
    titleEl.textContent = st.title || "Minato IOE";

    if (st.status === "solving") {
      badgeEl.className = "g-pill";
      badgeEl.textContent = `${solvedCount}/${totalCount}`;
    } else if (st.status === "ready") {
      if (totalCount > 0 && validCount === totalCount) {
        badgeEl.className = "g-pill ready";
        badgeEl.textContent = `${totalCount} câu ✓`;
      } else if (validCount > 0) {
        badgeEl.className = "g-pill warn";
        badgeEl.textContent = `${validCount}/${totalCount} ✓`;
      } else if (totalCount > 0) {
        badgeEl.className = "g-pill error";
        badgeEl.textContent = `0/${totalCount} lỗi`;
      } else {
        badgeEl.className = "g-pill ready";
        badgeEl.textContent = "0 câu";
      }
    } else if (st.status === "error") {
      badgeEl.className = "g-pill error";
      badgeEl.textContent = "Cần kiểm tra";
    } else {
      badgeEl.className = "g-pill ready";
      badgeEl.textContent = "Lắng nghe";
    }

    const classes = ["g-wrap"];
    if (minimized) classes.push("mini");
    else if (wideMode) classes.push("wide");
    wrap.className = classes.join(" ");

    toggleBtn.textContent = minimized ? "+" : "—";
    wideBtn.style.display = minimized ? "none" : "inline-block";
    fontBtn.style.display = minimized ? "none" : "inline-block";
    opBtn.style.display = minimized ? "none" : "inline-block";
    copyAllBtn.style.display = !minimized && totalCount > 0 ? "inline-block" : "none";

    const showProg = !minimized && (st.status === "solving" || st.status === "ready");
    progTrack.style.display = showProg ? "block" : "none";
    progFill.className = "g-prog-fill" + (st.status === "ready" ? " ready" : "");
    progFill.style.width = `${Math.min(100, Math.max(0, st.status === "ready" ? 100 : pct))}%`;

    subEl.style.display = minimized ? "none" : "flex";
    searchRow.style.display = !minimized && totalCount > 1 ? "flex" : "none";
    if (searchClearBtn) {
      searchClearBtn.style.display = searchQuery ? "inline-block" : "none";
    }
    navEl.style.display = !minimized && totalCount > 1 ? "flex" : "none";
    bodyEl.style.display = minimized ? "none" : "flex";
  }

  function updateSubbar(st, totalCount, warnCount) {
    const hasPassage = Boolean(st.shared_passage && st.shared_passage.trim());
    const subSig = JSON.stringify([
      st.subtitle,
      st.shared_passage,
      totalCount,
      warnCount,
      onlyReviewFilter,
      passageExpanded,
      minimized
    ]);
    if (subSig === lastSubSig) return;
    lastSubSig = subSig;

    subTextEl.textContent = st.subtitle || "";
    if (hasPassage && !minimized) {
      passageBtn.style.display = "inline-block";
      passageBtn.className = "g-passage-btn" + (passageExpanded ? " active" : "");
      passageBtn.textContent = passageExpanded ? "Ẩn bài đọc" : "Bài đọc ✓";
      passageBox.textContent = st.shared_passage;
      passageBox.style.display = passageExpanded ? "block" : "none";
    } else {
      passageBtn.style.display = "none";
      passageBox.style.display = "none";
    }
    if (warnCount > 0) {
      filterBtn.style.display = "inline-block";
      filterBtn.className = "g-filter-btn" + (onlyReviewFilter ? " active" : "");
      filterBtn.textContent = onlyReviewFilter
        ? `Hiện tất cả (${totalCount})`
        : `${warnCount} cần xem`;
    } else {
      filterBtn.style.display = "none";
    }
  }

  function createQuestionCard(key) {
    const el = document.createElement("div");
    el.className = "g-item";
    el.setAttribute("data-genio-card", key);

    const head = document.createElement("div");
    head.className = "g-item-head";
    const tags = document.createElement("div");
    tags.className = "g-item-tags";
    const idxEl = document.createElement("span");
    idxEl.className = "g-idx";
    const typeEl = document.createElement("span");
    typeEl.className = "g-type-tag";
    tags.appendChild(idxEl);
    tags.appendChild(typeEl);

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "g-btn";
    copyBtn.setAttribute("data-genio-action", "copy-item");
    copyBtn.setAttribute("data-genio-key", key);
    head.appendChild(tags);
    head.appendChild(copyBtn);

    const descEl = document.createElement("div");
    descEl.className = "g-desc";

    const promptEl = document.createElement("div");
    promptEl.className = "g-q";

    const ansEl = document.createElement("div");
    ansEl.className = "g-ans";

    const pairsEl = document.createElement("div");
    pairsEl.className = "g-pairs";

    const mediaWrap = document.createElement("div");
    mediaWrap.className = "g-media-row";
    const mediaControls = document.createElement("div");
    mediaControls.className = "g-media-controls";
    const audioBtn = document.createElement("button");
    audioBtn.type = "button";
    audioBtn.className = "g-btn";
    audioBtn.setAttribute("data-genio-action", "toggle-audio");
    audioBtn.setAttribute("data-genio-key", key);
    audioBtn.textContent = "Nghe audio";
    const imgBtn = document.createElement("button");
    imgBtn.type = "button";
    imgBtn.className = "g-btn";
    imgBtn.setAttribute("data-genio-action", "toggle-image");
    imgBtn.setAttribute("data-genio-key", key);
    imgBtn.textContent = "Xem ảnh";
    mediaControls.appendChild(audioBtn);
    mediaControls.appendChild(imgBtn);
    mediaWrap.appendChild(mediaControls);

    const noteEl = document.createElement("div");
    noteEl.className = "g-note";

    const warnEl = document.createElement("div");
    warnEl.className = "g-warn";

    el.appendChild(head);
    el.appendChild(descEl);
    el.appendChild(promptEl);
    el.appendChild(ansEl);
    el.appendChild(pairsEl);
    el.appendChild(mediaWrap);
    el.appendChild(noteEl);
    el.appendChild(warnEl);

    return {
      key,
      el,
      idxEl,
      typeEl,
      copyBtn,
      descEl,
      promptEl,
      ansEl,
      pairsEl,
      mediaWrap,
      audioBtn,
      imgBtn,
      audioEl: null,
      imgEl: null,
      noteEl,
      warnEl,
      sig: "",
      item: null
    };
  }

  function releaseCardMedia(rec) {
    if (rec.audioEl) {
      if (typeof rec.audioEl.pause === "function") rec.audioEl.pause();
      rec.audioEl.removeAttribute("src");
      rec.audioEl.remove();
      rec.audioEl = null;
      rec.audioBtn.textContent = "Nghe audio";
    }
    if (rec.imgEl) {
      rec.imgEl.removeAttribute("src");
      rec.imgEl.remove();
      rec.imgEl = null;
      rec.imgBtn.textContent = "Xem ảnh";
    }
  }

  function patchQuestionCard(rec, it, isPending) {
    const nextSig = computeItemSig(it, isPending);
    rec.item = it;
    if (rec.sig === nextSig) return;
    rec.sig = nextSig;

    const hasPairs = it.pairs.length > 0;
    rec.el.classList.toggle("pending-card", isPending);
    rec.el.classList.toggle("valid-card", !isPending && it.valid);
    rec.el.classList.toggle("warn-card", !isPending && !it.valid);
    rec.idxEl.textContent = `Câu ${it.index}`;

    if (it.kind_label) {
      rec.typeEl.textContent = it.kind_label;
      rec.typeEl.style.display = "inline-block";
    } else {
      rec.typeEl.style.display = "none";
    }

    if (!isPending && (hasPairs || it.answer)) {
      rec.copyBtn.style.display = "inline-block";
      rec.copyBtn.textContent = hasPairs ? "Copy cặp" : "Copy";
    } else {
      rec.copyBtn.style.display = "none";
    }

    if (it.description) {
      setRichQuestionText(rec.descEl, it.description);
      rec.descEl.style.display = "block";
    } else {
      rec.descEl.style.display = "none";
    }

    if (it.prompt) {
      setRichQuestionText(rec.promptEl, it.prompt);
      rec.promptEl.style.display = "block";
    } else {
      rec.promptEl.style.display = "none";
    }

    if (hasPairs) {
      rec.ansEl.style.display = "none";
      rec.pairsEl.style.display = "flex";
      rec.pairsEl.textContent = "";
      const frag = document.createDocumentFragment();
      it.pairs.forEach((pr, pIdx) => {
        const color = PAIR_COLORS[pIdx % PAIR_COLORS.length];
        const row = document.createElement("div");
        row.className = "g-pair-row";
        row.title = "Click để copy cặp nối";
        row.setAttribute("data-genio-action", "copy-pair");
        row.setAttribute("data-genio-key", rec.key);
        row.setAttribute("data-pair-idx", String(pIdx));

        const leftBox = document.createElement("div");
        leftBox.className = "g-pair-box";
        leftBox.style.borderColor = `${color}66`;
        const pNum = document.createElement("span");
        pNum.className = "g-pair-num";
        pNum.style.background = color;
        pNum.textContent = String(pIdx + 1);
        const lTxt = document.createElement("span");
        lTxt.textContent = pr.left;
        leftBox.appendChild(pNum);
        leftBox.appendChild(lTxt);

        const arrow = document.createElement("div");
        arrow.className = "g-pair-arrow";
        arrow.style.color = color;
        arrow.textContent = "→";

        const rightBox = document.createElement("div");
        rightBox.className = "g-pair-box";
        rightBox.style.borderColor = `${color}99`;
        rightBox.style.color = color;
        rightBox.textContent = pr.right;

        row.appendChild(leftBox);
        row.appendChild(arrow);
        row.appendChild(rightBox);
        frag.appendChild(row);
      });
      rec.pairsEl.appendChild(frag);
    } else {
      rec.pairsEl.style.display = "none";
      rec.ansEl.style.display = "block";
      rec.ansEl.className = "g-ans" + (isPending ? " pending" : it.valid ? "" : " warn");
      rec.ansEl.textContent = isPending ? "Đang giải..." : it.answer || "[Chưa có đáp án]";
    }

    const hasMedia = Boolean(it.audio_url || it.image_url);
    rec.mediaWrap.style.display = hasMedia ? "flex" : "none";
    rec.audioBtn.style.display = it.audio_url ? "inline-block" : "none";
    rec.imgBtn.style.display = it.image_url ? "inline-block" : "none";
    if (!it.audio_url && rec.audioEl) {
      releaseCardMedia(rec);
    }
    if (!it.image_url && rec.imgEl) {
      releaseCardMedia(rec);
    }

    if (it.note) {
      rec.noteEl.textContent = it.note;
      rec.noteEl.style.display = "block";
    } else {
      rec.noteEl.style.display = "none";
    }

    if (it.warning) {
      rec.warnEl.textContent = `! ${it.warning}`;
      rec.warnEl.style.display = "block";
    } else {
      rec.warnEl.style.display = "none";
    }
  }

  function itemMatchesSearch(it, q) {
    if (!q) return true;
    const hay = `${it.index} câu ${it.index} ${it.prompt} ${it.answer} ${it.description} ${it.note} ${it.warning}`.toLowerCase();
    return hay.includes(q);
  }

  function patchNavigationAndBody(st, warnCount) {
    const items = st.items;
    if (minimized) return;

    if (items.length === 0) {
      for (const rec of cardMap.values()) {
        releaseCardMedia(rec);
        rec.el.remove();
      }
      cardMap.clear();
      for (const nav of navMap.values()) {
        nav.btn.remove();
      }
      navMap.clear();
      emptyEl.textContent = st.subtitle || "Đang chờ tải đề thi...";
      emptyEl.style.display = "block";
      return;
    }

    emptyEl.style.display = "none";
    const activeKeys = new Set();
    const newCardsFrag = document.createDocumentFragment();
    const newNavFrag = document.createDocumentFragment();

    for (const it of items) {
      const key = itemKey(it);
      activeKeys.add(key);

      const hasPairs = it.pairs.length > 0;
      const isSolved = Boolean(it.answer) || hasPairs;
      const isPending = st.status === "solving" && !isSolved;

      // Keyed navigation pill
      if (items.length > 1) {
        const navClass = "g-nav-btn " + (isPending ? "solving" : it.valid ? "done" : "warn");
        const navSig = `${it.index}|${navClass}`;
        let navRec = navMap.get(key);
        if (!navRec) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.setAttribute("data-genio-nav", key);
          navRec = { btn, sig: "" };
          navMap.set(key, navRec);
          newNavFrag.appendChild(btn);
        }
        if (navRec.sig !== navSig) {
          navRec.sig = navSig;
          navRec.btn.className = navClass;
          navRec.btn.textContent = String(it.index);
        }
      }

      // Keyed question card (existing DOM node preserved in place!)
      let cardRec = cardMap.get(key);
      if (!cardRec) {
        cardRec = createQuestionCard(key);
        cardMap.set(key, cardRec);
        newCardsFrag.appendChild(cardRec.el);
      }
      patchQuestionCard(cardRec, it, isPending);

      const hideByFilter = onlyReviewFilter && warnCount > 0 && it.valid;
      const hideBySearch = !itemMatchesSearch(it, searchQuery);
      cardRec.el.classList.toggle("hidden", hideByFilter || hideBySearch);
    }

    // Prune removed items
    for (const [key, rec] of cardMap.entries()) {
      if (!activeKeys.has(key)) {
        releaseCardMedia(rec);
        rec.el.remove();
        cardMap.delete(key);
      }
    }
    for (const [key, navRec] of navMap.entries()) {
      if (!activeKeys.has(key) || items.length <= 1) {
        navRec.btn.remove();
        navMap.delete(key);
      }
    }

    if (newNavFrag.childNodes.length > 0) {
      navEl.appendChild(newNavFrag);
    }
    if (newCardsFrag.childNodes.length > 0) {
      bodyEl.appendChild(newCardsFrag);
    }
  }

  function renderNow(force) {
    if (!ensureMounted()) return;
    const st = currentState;
    const fullSig = computeFullSig(st);
    if (!force && fullSig === lastRenderedStateSig) {
      return;
    }
    lastRenderedStateSig = fullSig;
    renderCount += 1;

    const prevScrollTop = bodyEl ? bodyEl.scrollTop : 0;
    const items = st.items;
    const solvedCount = items.filter((it) => Boolean(it.answer) || it.pairs.length > 0).length;
    const validCount = items.filter((it) => it.valid).length;
    const warnCount = items.filter(
      (it) => (Boolean(it.answer) || it.pairs.length > 0) && !it.valid
    ).length;
    const pct =
      st.progress_pct > 0
        ? st.progress_pct
        : items.length > 0
          ? Math.round((solvedCount / items.length) * 100)
          : 0;

    updateHeaderAndProgress(st, solvedCount, validCount, items.length, pct);
    updateSubbar(st, items.length, warnCount);
    patchNavigationAndBody(st, warnCount);

    if (bodyEl && !minimized) {
      bodyEl.scrollTop = prevScrollTop;
    }
  }

  function scheduleRender(immediate) {
    if (immediate || typeof requestAnimationFrame !== "function") {
      if (pendingRaf !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(pendingRaf);
        pendingRaf = null;
      }
      renderNow(false);
      return;
    }
    if (pendingRaf !== null) return;
    pendingRaf = requestAnimationFrame(() => {
      pendingRaf = null;
      renderNow(false);
    });
  }

  function destroy() {
    if (pendingRaf !== null && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(pendingRaf);
      pendingRaf = null;
    }
    clearTimeout(toastTimer);
    document.removeEventListener("fullscreenchange", onFullscreenChange);
    window.removeEventListener("resize", onViewportResize);
    for (const rec of cardMap.values()) {
      releaseCardMedia(rec);
    }
    cardMap.clear();
    navMap.clear();
    if (host) {
      host.remove();
      host = null;
    }
    shadow = null;
    wrap = null;
    delete window.__genioPopup;
  }

  window.__genioPopup = {
    setState(next) {
      if (!next || typeof next !== "object") return;
      const normalized = normalizeState(next);
      const prevStatus = currentState.status;
      const prevExamKey = currentState.exam_key;
      currentState = normalized;
      window.__genioPendingState = normalized;

      const key = normalized.exam_key;
      const examChanged = key !== lastExamKey;
      if ((normalized.status === "solving" || normalized.status === "ready") && examChanged) {
        lastExamKey = key;
        onlyReviewFilter = false;
        passageExpanded = false;
        searchQuery = "";
        if (searchInput) searchInput.value = "";
        minimized = false;
      } else if (normalized.status === "error") {
        minimized = false;
      } else if (normalized.status === "listening" && !lastExamKey) {
        minimized = true;
      }

      const criticalTransition =
        examChanged || prevExamKey !== key || prevStatus !== normalized.status;
      scheduleRender(criticalTransition);
    },
    flush() {
      scheduleRender(true);
    },
    destroy,
    _debug() {
      return {
        renderCount,
        minimized,
        cardCount: cardMap.size,
        getCardElement: (key) => (cardMap.get(key) ? cardMap.get(key).el : null),
        getHost: () => host,
        getShadow: () => shadow
      };
    }
  };

  document.addEventListener("fullscreenchange", onFullscreenChange);
  window.addEventListener("resize", onViewportResize);

  if (document.documentElement) {
    renderNow(true);
  } else {
    document.addEventListener("DOMContentLoaded", () => renderNow(true), { once: true });
    setTimeout(() => renderNow(true), 50);
  }
})();
