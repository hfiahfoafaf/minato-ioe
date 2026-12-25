# GenIO Recon Toolkit (`tools/recon`)

Development-only toolkit implementing LeanREA + Windows Overlay (§26 of `GENIO_REMAKE_SPEC_v3_LEANREA.md`).

## Contract
- **Read-only** on original legacy artifacts.
- **No `--execute-target`** or automatic execution of legacy binaries.
- **No network upload** or AI API submission of raw/unsanitized artifacts.
- **Bounded output** on all CLI probes.
- **No secrets** committed to `manifests/`, `reports/`, `schemas/`, or `tests/fixtures/`.
