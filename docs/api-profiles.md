# AI Provider Profiles Guide

GenIO supports three provider types without recompiling:

## 1. Gemini Native
- **Base URL:** `https://generativelanguage.googleapis.com`
- **Path:** `/v1beta/models/{{model}}:generateContent`
- **Auth Mode:** `GoogleApiKey` (`x-goog-api-key` header)

## 2. OpenAI-Compatible Chat Completions
- **Base URL:** `https://your-gateway.example.com/v1`
- **Path:** `/chat/completions` (the URL preview prevents `/v1/v1` duplication)
- **Auth Mode:** `Bearer` (`Authorization: Bearer <key>`)
- Supports optional `SSE` streaming (`stream: true`).

## 3. Custom REST
- Configure HTTP Method (`GET`/`POST`/`PUT`/`PATCH`), URL/Path, Auth Mode, and JSON Body Template.
- Allowed template placeholders (JSON AST substituted, no script execution):
  - `{{model}}`
  - `{{system_prompt}}`
  - `{{user_prompt}}`
  - `{{questions_json}}`
  - `{{messages_json}}`
  - `{{max_output_tokens}}`
  - `{{temperature}}`
- Set **Extractor path** using dot/index notation (e.g. `data.result.text` or `choices.0.message.content`), and verify with **Test Response Mapping** before saving.
- Exporting a profile strips `secret_ref` and emits `requires_secret: true`; API keys are never exported.
