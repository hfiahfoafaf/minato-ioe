# Minato IOE — Linux Mint Real-Device Benchmark Report (ThinkPad X250 Target)

> **Status:** Template ready — awaiting measured execution on physical ThinkPad X250-class hardware after installing the CI-built `minato-ioe_*_amd64.deb` package.
> **Policy:** No RAM, CPU, startup, or soak performance claims are published until real measurements are recorded below using [`tools/linux/measure-baseline.sh`](../../tools/linux/measure-baseline.sh).

---

## 1. Test Environment

| Field | Value |
|---|---|
| Hardware | ThinkPad X250-class · Intel Core i5-5200U · 8 GB RAM · Intel HD Graphics 5500 |
| Screen resolution | _TBD (e.g. 1366×768)_ |
| OS / Edition | _TBD (Linux Mint 27 "Adrien" / Linux Mint 22.3 "Zena")_ |
| Desktop & Session | _TBD (Xfce X11 / Cinnamon X11 / Cinnamon Wayland)_ |
| Kernel & Mesa | _TBD (`uname -r`, `glxinfo -B`)_ |
| Minato IOE Build | _TBD (commit SHA, `eframe` Glow-only feature tree)_ |
| Tokio Workers | Default `2` (`GENIO_TOKIO_WORKERS=2` vs `GENIO_TOKIO_WORKERS=4` comparison) |
| Browser & Version | _TBD (Chromium / Google Chrome / Brave / Edge)_ |

---

## 2. Target Budgets vs Measured Results

| Scenario | Target | Measured (App-only) | Measured (Browser tree) | Pass/Fail |
|---|---:|---:|---:|---|
| Idle RSS (after warm-up) | ≤ 80 MB | _TBD_ | N/A | _Pending_ |
| Idle CPU (60s avg) | < 1% | _TBD_ | N/A | _Pending_ |
| Capture active, no AI job (5 min) | ≤ 105 MB | _TBD_ | _TBD_ | _Pending_ |
| One active analysis job (5 min) | ≤ 130 MB | _TBD_ | _TBD_ | _Pending_ |
| Cold startup (5 launches, median / p95) | < 3.0 s | _TBD_ | N/A | _Pending_ |
| Clean shutdown (10 cycles, 0 orphans) | 0 UI freeze, 0 orphans | _TBD_ | _TBD_ | _Pending_ |
| 30-min soak test (RSS delta) | No unbounded growth | _TBD_ | _TBD_ | _Pending_ |

---

## 3. Worker Thread Comparison (`GENIO_TOKIO_WORKERS=2` vs `4`)

- `GENIO_TOKIO_WORKERS=2`: _TBD_
- `GENIO_TOKIO_WORKERS=4`: _TBD_

---

## 4. Raw Command Outputs & Notes

```text
# Paste raw output of:
#   bash tools/linux/measure-baseline.sh minato-ioe 60
```
