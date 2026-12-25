# Observed Source Payload Schema (`getinfo`)

Derived from redacted inspection of legacy `data.out` (claim `GENIO-DATA-001`).

## Envelope
- Top-level JSON object:
  - `code` (`i64`, optional)
  - `message` (`string`, optional)
  - `IsSuccessed` (`bool`, optional)
  - `HaveError` (`bool`, optional)
  - `data` (`object`, required for valid exam payload)
    - `idExam`, `subjectName`, `excersiseName`, `timeDoing`, `startTime`, `examTime`, `timeserver`, `gameDesc`
    - **Sensitive (MUST REDACT / DO NOT PERSIST):** `user` (`AccountId`, `AccountName`, `FullName`, ...), `token`, `token_expired`
    - `game` (`object`, required)
      - `ExamType`, `examCode`, `gameId`, `examKey`, `Subject`, `totalPoint`
      - `question` (`array`, required, variable length >= 0 — **never hard-code 10**)

## Question Object (`data.game.question[]`)
- `id` (`i64` or `string`) -> normalized string ID
- `Point` (`f64`, optional)
- `type` (`i64` or `string`, optional — observed `10`, do not hard-code)
- `exerciseFormat` (`i64`, optional — observed `0`, `3`, do not hard-code)
- `STT` (`i64`, optional)
- `numTChar` (`i64`, optional)
- `Description` (`MediaOrTextNode`, optional): `{ dataType, type, content, contentId, Id, subjectId, orderTrue }`
  - Observed `dataType: 2, type: 2` with HTTPS audio URL (`https://...mp3`).
- `content` (`MediaOrTextNode`, optional): `{ dataType, type, content, ... }`
  - Observed `dataType: 0, type: 0` with plain text prompt.
- `ans` (`array` of `MediaOrTextNode`, optional — **0, 2, 4, or N choices, never hard-code 4**)
- `tans`, `tansDB` (unknown semantics across all exercise formats — kept redacted/optional, never assumed)
