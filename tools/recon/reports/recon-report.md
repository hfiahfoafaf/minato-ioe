# GenIO Phase 0 Recon Report (LeanREA Evidence Ledger)

**Date:** 2026-12-08  
**Method:** Static PyInstaller CArchive TOC + marshalled script constant/name inspection on read-only temp copies (`%TEMP%\re\genio_phase0`). Zero legacy binaries were executed.

## Evidence Ledger

```yaml
- claim_id: GENIO-ARC-001
  claim: "Gói legacy gồm 6 PyInstaller PE32+ executable dùng Python 3.13 (pyver=313)"
  status: seen
  source: "GenIO.exe, main_browser.exe, monitor.exe, read_data.exe, ai_generation.exe, print_output.exe"
  locator: "PE magic 4d5a9000... + PyInstaller MEI cookie pyver=313"
  method: "Static binary header & CArchive TOC inspection"
  tool_version: "python 3.12 stdlib struct/zlib"
  confidence: high
  counter_evidence: null
  next_test: "none"
  sensitivity: internal

- claim_id: GENIO-LAUNCH-001
  claim: "GenIO.exe nhận API key qua tkinter.simpledialog và ghi thẳng ra file plaintext api.inp, sau đó spawn main_browser.exe, monitor.exe, print_output.exe"
  status: seen
  source: "GenIO.exe_extracted/run.raw_script"
  locator: "co_consts in get_api_key ('api.inp', 'w') & start_processes ('main_browser.exe', 'monitor.exe', 'print_output.exe')"
  method: "Python marshal code-object inspection"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "Verify Windows Credential Manager replaces api.inp in genio-secrets tests"
  sensitivity: internal

- claim_id: GENIO-CAP-001
  claim: "main_browser.exe dùng playwright.sync_api mở Chromium (headless=False) tới https://ioe.vn/trang-chu và bắt mọi HTTP response có 'getinfo' trong URL để ghi JSON ra data.out"
  status: seen
  source: "main_browser.exe_extracted/main_browser.raw_script"
  locator: "co_consts ('https://ioe.vn/trang-chu', 'response', 'getinfo', 'data.out')"
  method: "Python marshal code-object inspection"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "Test CDP loopback Network.responseReceived filter in genio-browser"
  sensitivity: internal

- claim_id: GENIO-MON-001
  claim: "monitor.exe poll os.path.getmtime('data.out') mỗi 1 giây và gọi lần lượt read_data.exe rồi ai_generation.exe"
  status: seen
  source: "monitor.exe_extracted/monitor.raw_script"
  locator: "co_names ('getmtime', 'run', 'sleep') & co_consts ('data.out', 'read_data.exe', 'ai_generation.exe', 1)"
  method: "Python marshal code-object inspection"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "none"
  sensitivity: internal

- claim_id: GENIO-READ-001
  claim: "read_data.exe sao chép nguyên văn data.out (kể cả token/user) và nối thêm chuỗi prompt cố định ra question.inp"
  status: seen
  source: "read_data.exe_extracted/read_data.raw_script + question.inp"
  locator: "co_consts ('data.out', 'question.inp', '\\nIdentify exercises as reading comprehension...')"
  method: "Python marshal code-object inspection + file diff"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "Verify genio-parser redacts token/user before persistence and prompt building"
  sensitivity: internal

- claim_id: GENIO-AI-001
  claim: "ai_generation.exe đọc api.inp, POST tới endpoint cố định gemini-2.0-flash:generateContent với header X-goog-api-key, không thấy timeout hay retry, lấy candidates[0].content.parts[0].text ghi vào answer.out"
  status: seen
  source: "ai_generation.exe_extracted/ai_generation.raw_script"
  locator: "co_consts ('https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent', 'X-goog-api-key', 'candidates', 0, 'content', 'parts', 'text')"
  method: "Python marshal code-object inspection"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "Verify Gemini, OpenAI-compatible, and Custom REST adapters with mock HTTP tests"
  sensitivity: internal

- claim_id: GENIO-UI-001
  claim: "print_output.exe mở cửa sổ Tkinter ScrolledText và poll answer.out mỗi 1000ms"
  status: seen
  source: "print_output.exe_extracted/print_output.raw_script"
  locator: "co_consts ('answer.out', 1000) + co_names ('ScrolledText', 'getmtime', 'after')"
  method: "Python marshal code-object inspection"
  tool_version: "python 3.12 marshal"
  confidence: high
  counter_evidence: null
  next_test: "Verify event-driven egui Results view updates without file polling"
  sensitivity: internal

- claim_id: GENIO-DATA-001
  claim: "Payload mẫu data.out chứa envelope (code, message, IsSuccessed, HaveError, data.token, data.user, data.game.question[]) với 10 câu hỏi, type=10, exerciseFormat in {0, 3}, Description (audio URL dataType=2), content (text dataType=0), 4 choices trong ans[]"
  status: seen
  source: "data.out (inspected redacted structure only)"
  locator: "data.game.question[0..9]"
  method: "Read-only JSON schema inspection"
  tool_version: "python 3.12 json"
  confidence: high
  counter_evidence: "Chỉ mới quan sát 1 payload mẫu; các dạng bài khác (điền từ, nối câu, HTML, ảnh) có thể có số câu, số ans và type/exerciseFormat khác"
  next_test: "Golden fixture tests covering 0, 1, N questions, 0..5 choices, HTML fragments, missing fields"
  sensitivity: secret-bearing-in-original

- claim_id: GENIO-DATA-002
  claim: "Ý nghĩa đầy đủ của các giá trị type, exerciseFormat, tans, tansDB trên mọi dạng bài IOE"
  status: unknown
  source: "data.out"
  locator: "data.game.question[*].{type,exerciseFormat,tans,tansDB}"
  method: "Static JSON inspection"
  tool_version: "python 3.12 json"
  confidence: low
  counter_evidence: "Chỉ thấy type=10, exerciseFormat=0|3, tans=[], tansDB=null trong mẫu"
  next_test: "Preserve as optional metadata in SafeMetadata without branching/assuming values"
  sensitivity: public
```
