#!/usr/bin/env python3
"""Sanitize a captured JSON payload into a safe fixture by removing secrets/PII."""
import argparse
import json
import pathlib
from typing import Any

SENSITIVE_KEYS = {
    "token",
    "accesstoken",
    "refreshtoken",
    "cookie",
    "authorization",
    "apikey",
    "password",
    "secret",
    "accountid",
    "accountname",
    "fullname",
    "email",
    "phone",
    "token_expired",
}


def sanitize(value: Any) -> Any:
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            kl = k.lower().replace("_", "")
            if k == "user" and isinstance(v, dict):
                out[k] = {
                    "AccountType": 0,
                    "AccountId": 0,
                    "AccountName": "redacted_user",
                    "FullName": "[REDACTED]",
                    "GradeLevel": v.get("GradeLevel", 0),
                    "round": v.get("round", 0),
                    "Level": v.get("Level", 0),
                    "Point": 0,
                    "provinName": None,
                }
            elif kl in SENSITIVE_KEYS or any(s in kl for s in ("token", "secret", "cookie", "password", "apikey")):
                out[k] = "[REDACTED]" if not isinstance(v, bool) else False
            else:
                out[k] = sanitize(v)
        return out
    if isinstance(value, list):
        return [sanitize(item) for item in value]
    return value


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("input_json")
    ap.add_argument("output_json")
    args = ap.parse_args()

    raw = json.loads(pathlib.Path(args.input_json).read_text(encoding="utf-8"))
    cleaned = sanitize(raw)
    pathlib.Path(args.output_json).write_text(
        json.dumps(cleaned, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
