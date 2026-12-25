# GenIO Remake Security Threat Model

## 1. Protected Assets
- User AI provider API keys (`secret_ref` -> Windows Credential Manager)
- Browser session cookies/tokens (never persisted, never logged)
- Account identifiers (`user.AccountId`, `AccountName`, `FullName`, `token`)
- Exam questions, AI suggestions, and local SQLite/log files
- Custom endpoint configurations

## 2. Controls Implemented
| Threat | Mitigation | Crate / Verification |
|---|---|---|
| Plaintext API key in `api.inp` or `config.toml` | Store secrets in Windows Credential Manager via `SecretStore`; `config.toml` & SQLite store `secret_ref` only; `SecretString` never implements `Debug`/`Serialize` | `genio-secrets`, security tests |
| Secret leak in logs/diagnostics/exports | Recursive `Redactor` strips sensitive keys + bearer/API-key patterns; profile export strips `secret_ref` and emits `requires_secret: true` | `genio-telemetry`, `genio-parser` |
| Cross-origin redirect leaking `Authorization` / `x-goog-api-key` | Custom `reqwest::redirect::Policy` strips auth headers or blocks cross-origin redirects | `genio-providers` |
| Unencrypted `http://` custom endpoint | Explicit UI warning + requires `allow_insecure_http` confirmation | `genio-providers`, `genio-ui` |
| Code execution in Custom REST templates | Whitelisted JSON AST placeholder substitution only; zero JS/Python/shell eval | `genio-providers` |
| XSS / script injection in HTML question fragments | Strip `<script>`, `<iframe>`, `on*`, `javascript:` / `file:` URLs; allow only `http`/`https` media links | `genio-parser` |
| Oversized JSON / HTTP response DoS | Hard caps on input JSON (10 MiB default) and HTTP response body (8 MiB default) + timeouts | `genio-parser`, `genio-providers` |
| CDP remote debugging exposed on LAN | Bind `127.0.0.1:0` loopback only, dedicated GenIO profile dir, domain allowlist | `genio-browser` |
| Legacy `api.inp` exposure | **Action required by user:** revoke old key present in legacy archive; never commit legacy files | `.gitignore`, CI check |
