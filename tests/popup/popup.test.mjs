import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const POPUP_SRC = fs.readFileSync(
  path.resolve(process.cwd(), "crates/genio-browser/src/popup.js"),
  "utf8"
);

class FakeClassList {
  constructor(el) {
    this.el = el;
    this.set = new Set();
  }
  syncFromString(str) {
    this.set = new Set(String(str || "").split(/\s+/).filter(Boolean));
  }
  toString() {
    return Array.from(this.set).join(" ");
  }
  add(...names) {
    for (const n of names) this.set.add(n);
    this.el._className = this.toString();
  }
  remove(...names) {
    for (const n of names) this.set.delete(n);
    this.el._className = this.toString();
  }
  toggle(name, force) {
    if (force === undefined) {
      if (this.set.has(name)) this.set.delete(name);
      else this.set.add(name);
    } else if (force) {
      this.set.add(name);
    } else {
      this.set.delete(name);
    }
    this.el._className = this.toString();
    return this.set.has(name);
  }
  contains(name) {
    return this.set.has(name);
  }
}

class FakeNode {
  constructor(nodeName) {
    this.nodeName = nodeName;
    this.parentNode = null;
    this.childNodes = [];
    this.attributes = new Map();
    this.listeners = new Map();
    this.style = {
      _props: new Map(),
      setProperty(k, v) {
        this._props.set(k, v);
      }
    };
    this._className = "";
    this.classList = new FakeClassList(this);
    this._textContent = "";
    this.scrollTop = 0;
    this.offsetWidth = 392;
    this.id = "";
    this.title = "";
    this.type = "";
    this.value = "";
    this.placeholder = "";
    this.controls = false;
    this.src = "";
    this.alt = "";
    this.shadowRoot = null;
  }

  dispatchEvent(type) {
    const set = this.listeners.get(type);
    if (!set) return;
    for (const fn of set) {
      fn({ target: this, stopPropagation() {} });
    }
  }

  get className() {
    return this._className;
  }
  set className(v) {
    this._className = String(v || "");
    this.classList.syncFromString(this._className);
  }

  get textContent() {
    if (this.nodeName === "#text") return this._textContent;
    if (this.childNodes.length === 0) return this._textContent;
    return this.childNodes.map((c) => c.textContent).join("");
  }
  set textContent(val) {
    this.childNodes = [];
    this._textContent = String(val ?? "");
  }

  appendChild(child) {
    if (child.nodeName === "#fragment") {
      const items = [...child.childNodes];
      child.childNodes = [];
      for (const c of items) this.appendChild(c);
      return child;
    }
    if (child.parentNode) {
      child.remove();
    }
    child.parentNode = this;
    this.childNodes.push(child);
    return child;
  }

  remove() {
    if (!this.parentNode) return;
    const idx = this.parentNode.childNodes.indexOf(this);
    if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
    this.parentNode = null;
  }

  setAttribute(k, v) {
    this.attributes.set(k, String(v));
  }
  getAttribute(k) {
    return this.attributes.has(k) ? this.attributes.get(k) : null;
  }
  removeAttribute(k) {
    this.attributes.delete(k);
    if (k === "src") this.src = "";
  }

  attachShadow() {
    this.shadowRoot = new FakeNode("#shadow");
    return this.shadowRoot;
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(fn);
  }
  removeEventListener(type, fn) {
    if (this.listeners.has(type)) this.listeners.get(type).delete(fn);
  }

  getBoundingClientRect() {
    return { left: 20, top: 20, width: 392, height: 420 };
  }

  closest(selector) {
    let cur = this;
    while (cur) {
      if (selector === "button" && cur.nodeName === "BUTTON") return cur;
      if (selector.startsWith("[") && selector.endsWith("]")) {
        const attr = selector.slice(1, -1);
        if (cur.attributes && cur.attributes.has(attr)) return cur;
      }
      cur = cur.parentNode;
    }
    return null;
  }

  querySelectorAll(pred) {
    const out = [];
    const walk = (node) => {
      if (pred(node)) out.push(node);
      for (const c of node.childNodes) walk(c);
    };
    walk(this);
    return out;
  }
}

function createPopupSandbox() {
  const documentElement = new FakeNode("HTML");
  const body = new FakeNode("BODY");
  documentElement.appendChild(body);
  const docListeners = new Map();
  const winListeners = new Map();

  const doc = {
    documentElement,
    body,
    fullscreenElement: null,
    createElement: (tag) => new FakeNode(tag.toUpperCase()),
    createTextNode: (txt) => {
      const n = new FakeNode("#text");
      n._textContent = String(txt);
      return n;
    },
    createDocumentFragment: () => new FakeNode("#fragment"),
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      if (docListeners.has(type)) docListeners.get(type).delete(fn);
    }
  };

  const sandbox = {
    URL,
    Map,
    Set,
    JSON,
    Math,
    Number,
    String,
    Boolean,
    Array,
    setTimeout,
    clearTimeout,
    document: doc,
    location: { hostname: "ioe.vn" },
    navigator: { clipboard: { writeText: () => Promise.resolve() } },
    innerWidth: 1280,
    innerHeight: 720,
    __GENIO_POPUP_TEST_MODE__: true,
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      if (winListeners.has(type)) winListeners.get(type).delete(fn);
    }
  };
  sandbox.window = sandbox;
  sandbox.top = sandbox;
  sandbox.self = sandbox;

  vm.createContext(sandbox);
  vm.runInContext(POPUP_SRC, sandbox);

  return {
    popup: sandbox.__genioPopup,
    sandbox,
    docListeners,
    winListeners
  };
}

test("CSS omits backdrop-filter blur and perpetual glow animations", () => {
  assert.equal(POPUP_SRC.includes("backdrop-filter"), false);
  assert.equal(POPUP_SRC.includes("ready-glow"), false);
  assert.equal(POPUP_SRC.includes("solving-glow"), false);
  assert.equal(POPUP_SRC.includes("prefers-reduced-motion"), true);
});

test("starts in compact mode for listening state and expands on exam load", () => {
  const { popup } = createPopupSandbox();
  assert.equal(popup._debug().minimized, true);

  popup.setState({
    exam_key: "exam-1",
    status: "solving",
    title: "Bài thi thử IOE",
    subtitle: "Đang giải 0/2...",
    progress_pct: 10,
    items: [
      { question_id: "q1", index: 1, prompt: "Hello ___", answer: "", valid: false },
      { question_id: "q2", index: 2, prompt: "World ___", answer: "", valid: false }
    ]
  });
  popup.flush();

  assert.equal(popup._debug().minimized, false);
  assert.equal(popup._debug().cardCount, 2);
});

test("progress-only and single-item updates preserve unchanged question DOM node identity", () => {
  const { popup } = createPopupSandbox();

  const baseItems = [
    { question_id: "q1", index: 1, prompt: "Question 1", answer: "", valid: false },
    { question_id: "q2", index: 2, prompt: "Question 2", answer: "", valid: false }
  ];

  popup.setState({
    exam_key: "exam-2",
    status: "solving",
    title: "Exam 2",
    subtitle: "Đang giải 0/2...",
    progress_pct: 10,
    items: baseItems
  });
  popup.flush();

  const card1Before = popup._debug().getCardElement("qid:q1");
  const card2Before = popup._debug().getCardElement("qid:q2");
  assert.ok(card1Before);
  assert.ok(card2Before);

  // Progress-only update (subtitle + pct change, items identical)
  popup.setState({
    exam_key: "exam-2",
    status: "solving",
    title: "Exam 2",
    subtitle: "Đang giải 0/2 (đang xử lý)...",
    progress_pct: 35,
    items: baseItems
  });
  popup.flush();

  assert.strictEqual(popup._debug().getCardElement("qid:q1"), card1Before);
  assert.strictEqual(popup._debug().getCardElement("qid:q2"), card2Before);

  // Update only Q1 answer; Q2 node must remain identical
  popup.setState({
    exam_key: "exam-2",
    status: "solving",
    title: "Exam 2",
    subtitle: "Đang giải 1/2...",
    progress_pct: 50,
    items: [
      { question_id: "q1", index: 1, prompt: "Question 1", answer: "A. apple", valid: true },
      { question_id: "q2", index: 2, prompt: "Question 2", answer: "", valid: false }
    ]
  });
  popup.flush();

  assert.strictEqual(popup._debug().getCardElement("qid:q1"), card1Before);
  assert.strictEqual(popup._debug().getCardElement("qid:q2"), card2Before);
  assert.ok(card1Before.textContent.includes("A. apple"));
});

test("repeated identical setState calls do not re-render", () => {
  const { popup } = createPopupSandbox();
  const state = {
    exam_key: "exam-same",
    status: "ready",
    title: "Exam Same",
    subtitle: "1/1 hợp lệ",
    progress_pct: 100,
    items: [
      { question_id: "q1", index: 1, prompt: "Prompt", answer: "B. banana", valid: true }
    ]
  };
  popup.setState(state);
  popup.flush();
  const countAfterFirst = popup._debug().renderCount;

  popup.setState(state);
  popup.flush();
  popup.setState(state);
  popup.flush();

  assert.equal(popup._debug().renderCount, countAfterFirst);
});

test("safely renders HTML-looking text and rejects unsafe media schemes", () => {
  const { popup } = createPopupSandbox();
  const xssPrompt = '<img src=x onerror="alert(1)"><script>evil()</script> Tiếng Việt dài đầy đủ dấu';
  popup.setState({
    exam_key: "exam-sec",
    status: "ready",
    title: "Security Fixture",
    subtitle: "1/1",
    progress_pct: 100,
    items: [
      {
        question_id: "q-xss",
        index: 1,
        prompt: xssPrompt,
        answer: "<b>A</b>",
        valid: true,
        audio_url: "javascript:alert(1)",
        image_url: "file:///etc/passwd"
      },
      {
        question_id: "q-safe-media",
        index: 2,
        prompt: "Listen carefully",
        answer: "C. cat",
        valid: true,
        audio_url: "https://cdn.example.invalid/audio.mp3",
        image_url: "data:image/svg+xml,<svg/>"
      }
    ]
  });
  popup.flush();

  const xssCard = popup._debug().getCardElement("qid:q-xss");
  assert.ok(xssCard.textContent.includes("<script>evil()</script>"));
  assert.equal(xssCard.querySelectorAll((n) => n.nodeName === "SCRIPT").length, 0);
  assert.equal(xssCard.querySelectorAll((n) => n.nodeName === "IMG").length, 0);

  // Media buttons for unsafe schemes must stay hidden
  const xssMediaButtons = xssCard.querySelectorAll(
    (n) =>
      n.attributes.get("data-genio-action") === "toggle-audio" ||
      n.attributes.get("data-genio-action") === "toggle-image"
  );
  assert.ok(xssMediaButtons.every((b) => b.style.display === "none"));

  // Safe https audio allowed, data: image rejected
  const safeCard = popup._debug().getCardElement("qid:q-safe-media");
  const audioBtn = safeCard.querySelectorAll(
    (n) => n.attributes.get("data-genio-action") === "toggle-audio"
  )[0];
  const imgBtn = safeCard.querySelectorAll(
    (n) => n.attributes.get("data-genio-action") === "toggle-image"
  )[0];
  assert.equal(audioBtn.style.display, "inline-block");
  assert.equal(imgBtn.style.display, "none");
});

test("handles large exam fixture (50 questions), exam switch, error recovery, and clean destroy", () => {
  const { popup, sandbox, docListeners, winListeners } = createPopupSandbox();

  const largeItems = Array.from({ length: 50 }, (_, idx) => ({
    question_id: `big-${idx + 1}`,
    index: idx + 1,
    prompt: `Câu hỏi số ${idx + 1}: Choose the best option for sentence ${idx + 1}.`,
    answer: `A. Option ${idx + 1}`,
    valid: idx % 10 !== 0
  }));

  popup.setState({
    exam_key: "exam-big",
    status: "ready",
    title: "Large Exam",
    subtitle: "45/50 hợp lệ",
    progress_pct: 100,
    items: largeItems
  });
  popup.flush();
  assert.equal(popup._debug().cardCount, 50);

  // Error state recovery
  popup.setState({
    exam_key: "exam-err",
    status: "error",
    title: "Lỗi giải AI",
    subtitle: "Timeout",
    progress_pct: 0,
    items: []
  });
  popup.flush();
  assert.equal(popup._debug().cardCount, 0);
  assert.equal(popup._debug().minimized, false);

  // Destroy removes host and listeners cleanly
  popup.destroy();
  assert.equal(sandbox.__genioPopup, undefined);
  assert.equal(docListeners.get("fullscreenchange").size, 0);
  assert.equal(winListeners.get("resize").size, 0);
});

test("quick search filters cards, shared passage toggles, warning displays, and badge reflects valid count", () => {
  const { popup } = createPopupSandbox();

  popup.setState({
    exam_key: "exam-reading",
    status: "ready",
    title: "Cities of The Future",
    subtitle: "1/2 câu ✓ • 850 ms • gemini-3.5-flash-lite",
    shared_passage: "Researchers recently gave 1,000 people a questionnaire about Cities of The Future.",
    progress_pct: 100,
    items: [
      {
        question_id: "1573054",
        index: 1,
        prompt: "What were some people anxious about?",
        answer: "D. Dark, dangerous places",
        note: "Đoạn văn nêu rõ dark, dangerous places.",
        warning: "",
        valid: true
      },
      {
        question_id: "1573058",
        index: 2,
        prompt: "What was one area of uncertainty mentioned about future cities?",
        answer: "[Chưa có đáp án]",
        note: "",
        warning: "Model không trả về kết quả cho câu hỏi này.",
        valid: false
      }
    ]
  });
  popup.flush();

  const shadow = popup._debug().getShadow();
  const badge = shadow.querySelectorAll((n) => n.classList.contains("g-pill"))[0];
  assert.equal(badge.textContent, "1/2 ✓");
  assert.ok(badge.classList.contains("warn"));

  // Warning line renders on invalid card
  const card2 = popup._debug().getCardElement("qid:1573058");
  assert.ok(card2.textContent.includes("! Model không trả về kết quả"));

  // Shared passage button toggles passage drawer
  const passageBtn = shadow.querySelectorAll((n) => n.classList.contains("g-passage-btn"))[0];
  const passageBox = shadow.querySelectorAll((n) => n.classList.contains("g-passage-box"))[0];
  assert.equal(passageBtn.style.display, "inline-block");
  assert.equal(passageBox.style.display, "none");
  passageBtn.dispatchEvent("click");
  assert.equal(passageBox.style.display, "block");
  assert.ok(passageBox.textContent.includes("Cities of The Future"));

  // Quick search filters to matching question without recreating DOM nodes
  const card1Before = popup._debug().getCardElement("qid:1573054");
  const searchInput = shadow.querySelectorAll((n) => n.classList.contains("g-search-in"))[0];
  searchInput.value = "uncertainty";
  searchInput.dispatchEvent("input");
  assert.equal(card1Before.classList.contains("hidden"), true);
  assert.equal(card2.classList.contains("hidden"), false);
  assert.strictEqual(popup._debug().getCardElement("qid:1573054"), card1Before);

  // Clear search restores both cards
  const clearBtn = shadow.querySelectorAll((n) => n.title === "Xóa từ khóa tìm kiếm")[0];
  clearBtn.dispatchEvent("click");
  assert.equal(card1Before.classList.contains("hidden"), false);
  assert.equal(card2.classList.contains("hidden"), false);
});
