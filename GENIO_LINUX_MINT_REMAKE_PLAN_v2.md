# GENIO — Linux Mint Premium Remake & Engineering Blueprint

> **Project:** GENIO Desktop  
> **Plan version:** 2.0 — Implementation-ready  
> **Prepared:** 2026-12-25  
> **Source audited:** `genio-remake-main.zip` (workspace snapshot dated 2026-12-08)  
> **Primary platform:** Linux Mint 27 “Adrien” / Linux Mint 22.3 “Zena”  
> **Primary hardware target:** ThinkPad X250-class laptop · Intel Core i5-5200U · 8 GB RAM · Intel HD Graphics 5500  
> **Engineering policy:** preserve working Rust/domain logic; replace platform assumptions; redesign the UI and popup as a coherent premium product; measure every optimization.

---

## Document map

| Part | Focus | Deliverable |
|---|---|---|
| 01 | Executive direction | Scope, priorities and non-negotiable rules |
| 02 | Source audit | Existing architecture, concrete blockers and risks |
| 03 | Linux architecture | Platform abstraction, XDG, browser/CDP and secrets |
| 04 | Premium UI system | Design tokens, layout, page specifications and interaction rules |
| 05 | Popup redesign | Compact/expanded modes, render diffing, safe DOM and motion |
| 06 | Performance engineering | RAM/CPU budgets, profiling and low-spec behavior |
| 07 | Reliability and security | Migration, process lifecycle, keyring and diagnostics |
| 08 | Linux packaging | `.deb`, portable bundle, icons, desktop integration |
| 09 | GitHub Actions | CI gates, build/test, GUI smoke test, artifacts and releases |
| 10 | Validation matrix | Unit, integration, desktop, browser and hardware tests |
| 11 | Phased execution | Small batches, acceptance gates and rollback |
| 12 | Agent contract | Rules for Claude / Antigravity / contributors |

## 01 — Executive direction

### 1.1 Product vision

Remake GENIO as a **polished, lightweight, native Linux desktop application**. The finished product should feel intentional and premium without imitating a heavy web dashboard. It should open quickly, remain calm while idle, make its primary actions obvious, and keep browser capture unobtrusive.

The product has two connected surfaces:

1. **GENIO Desktop** — the main Rust/egui application for overview, capture, questions, answers, history, AI providers, diagnostics and settings.
2. **GENIO Browser Popup** — a compact overlay injected into supported Chromium-based browsers. It should be readable, draggable, responsive and cheap to update.

Both surfaces must share one design language, but they must not share unnecessary runtime code. The desktop remains native Rust; the browser popup remains a small isolated JavaScript/CSS layer.

### 1.2 Core decisions

| Decision | Required direction | Reason |
|---|---|---|
| Main runtime | Keep Rust | Current workspace already separates application, domain, storage, providers and UI |
| Main UI | Keep `eframe` / `egui` | Avoid adding Electron or a bundled WebView process |
| Renderer | Evaluate `egui_glow` / OpenGL first | Candidate low-overhead path for Intel HD 5500; must be measured on target hardware |
| Linux paths | XDG Base Directory Specification | Correct user-scoped Linux locations |
| Secrets | Linux Secret Service via `keyring` | No plaintext API-key fallback |
| Browser | Chromium-family CDP adapter | Preserve current capture design and isolate OS differences |
| Popup | Keep Shadow DOM; replace full rebuilds | Keep page-style isolation while reducing DOM churn |
| CI | GitHub Actions | Repeatable Linux build, test, package and artifact generation |
| Primary package | `.deb` | Best first-class fit for Linux Mint |
| Performance strategy | Profile, then optimize | Avoid speculative micro-optimizations or weaker security |

### 1.3 Non-negotiable quality rules

- Do not rewrite the application from zero unless a measured architectural defect justifies it.
- Do not replace the Rust backend with Python, Electron, Tauri or an embedded browser UI.
- Do not remove current user-visible capabilities merely to reduce code size.
- Do not silently migrate, overwrite or delete user data.
- Do not store API keys, cookies, browser tokens or session data in plaintext files.
- Do not weaken TLS, parser limits, redirect checks, browser sandboxing or CDP loopback binding.
- Do not use permanent animation, heavy blur or animated gradients to make the UI appear premium.
- Do not run network, keyring, database or process-wait operations on the egui frame thread.
- Do not claim low RAM usage until measurements exist on the target laptop.
- Every phase must build and test before the next phase begins.

### 1.4 Supported Linux Mint scope

Official Linux Mint release information currently lists Linux Mint 27 “Adrien” (Ubuntu Resolute package base, supported until April 2031) and Linux Mint 22.3 “Zena” (Ubuntu Noble package base, supported until April 2029). Target both, but build the first x86_64 release against the older Ubuntu 24.04 / Noble userspace baseline so the binary does not accidentally depend on newer glibc symbols.

| Target | Desktop | Priority | Validation |
|---|---|---:|---|
| Mint 27 Xfce | X11 | P0 | Main low-resource target |
| Mint 27 Cinnamon | X11 | P0 | Main desktop compatibility |
| Mint 22.3 Xfce | X11 | P0 | Older supported package base |
| Mint 22.3 Cinnamon | X11 | P1 | Desktop compatibility |
| Mint 27 Cinnamon | Wayland session, where available | P1 | Window, file-dialog, keyboard and focus behavior |
| Mint 22.3 Cinnamon | Wayland session, where available | P2 | Compatibility confirmation |

**Recommendation for the X250:** use Xfce for the performance baseline. Cinnamon remains a supported desktop target, not a requirement to use it on the lowest-resource machine.

References: [Linux Mint supported versions](https://linuxmint.com/download_all.php), [Linux Mint 27 release announcement](https://blog.linuxmint.com/?p=5131), [Linux Mint 22.3 release announcement](https://blog.linuxmint.com/?p=4981), [Mint desktop editions](https://linuxmint.com/download.php).

---

## 02 — Source audit: preserve the good, repair the blockers

### 2.1 Workspace map

The supplied archive contains an established Rust workspace with eleven crates. Keep this separation and move platform-specific behavior behind explicit interfaces.

| Crate | Responsibility in supplied source | Remake decision |
|---|---|---|
| `genio-domain` | Config, domain types, events, jobs, providers and results | Preserve; add versioned portable preferences only |
| `genio-parser` | Parsing, sanitizing, validation and redaction | Preserve security limits; expand tests |
| `genio-storage` | SQLite persistence, migrations and writer actor | Preserve the writer actor; add paging/retention only when measured |
| `genio-providers` | AI provider adapters and HTTP calls | Preserve; add cancellation and failure tests where missing |
| `genio-ai` | Analysis modes, batching and structured results | Preserve; keep concurrency bounded |
| `genio-secrets` | Secret storage abstraction and Windows store | Keep the trait; add Linux Secret Service implementation |
| `genio-telemetry` | Structured logging and redaction | Preserve; add XDG state paths and redaction tests |
| `genio-application` | Bootstrap, controller, lifecycle and orchestration | Extract concrete OS dependencies behind interfaces |
| `genio-browser` | Browser detection, CDP and popup injection | Keep CDP protocol; replace Windows-only discovery/process code |
| `genio-ui` | Main egui interface, pages and theme | Keep toolkit; modularize and redesign progressively |
| `genio-app` | Executable entry point | Make paths, renderer, process lifecycle and CLI platform-aware |

### 2.2 Verified source findings

These findings come from the supplied ZIP, not assumptions:

| Priority | File / symbol | Current condition | Required action |
|---|---|---|---|
| P0 | `crates/genio-app/src/main.rs` | Calls `AppPaths::default_windows()` directly | Add `default_for_current_platform()` |
| P0 | `crates/genio-application/src/lib.rs` | `AppController` constructs `WindowsCredentialStore` directly | Inject a platform-created `SecretStore` |
| P0 | `crates/genio-secrets/src/lib.rs` | Only `WindowsCredentialStore` is implemented | Add Linux Secret Service backend and factory |
| P0 | Workspace `Cargo.toml` | `keyring` enables only `windows-native` | Use target-specific keyring features and verify the exact crate feature names at lockfile resolution |
| P0 | `crates/genio-application/Cargo.toml` | `windows-sys` is unconditional | Move it to Windows-only target dependencies |
| P0 | `crates/genio-browser/src/lib.rs` | Uses `WindowsCdpBrowserAdapter` and Windows-oriented discovery | Rename to a platform-neutral CDP adapter and isolate browser launching |
| P0 | `crates/genio-application/src/lib.rs` | Non-Windows single-instance behavior is not a real Linux lock | Use a kernel-managed lock (`flock` or an audited Rust crate) |
| P1 | `.github/workflows/ci.yml` | Workflow is Windows-only and uses PowerShell / Inno Setup | Keep it for Windows regression; add a Linux workflow |
| P1 | Workspace root | Supplied ZIP has no `Cargo.lock` | Generate and commit the lockfile before CI becomes a release gate |
| P1 | `crates/genio-domain/src/config.rs` | Uses `start_with_windows` | Migrate to platform-neutral `start_on_login` while preserving old config migration |
| P1 | `crates/genio-ui/src/lib.rs` | Calls `rt.block_on()` in close handling | Replace with asynchronous shutdown state machine |
| P1 | `crates/genio-ui/src/lib.rs` | Periodic repaint at 90 ms / 120 ms / 220 ms | Move to event-driven updates and slower fallback polling |
| P1 | `crates/genio-browser/src/popup.js` | Uses `backdrop-filter: blur(20px)` and multiple shadow/glow layers | Replace with opaque surfaces and restrained elevation |
| P1 | `crates/genio-browser/src/popup.js` | `setState()` calls `render()`; navigation/body children are cleared and rebuilt | Implement keyed partial updates |
| P2 | `crates/genio-ui/src/pages.rs` | Large monolithic page file | Split one page family at a time, max 8–10 files per batch |
| P2 | Main window | Initial 1280×800 with 1024×650 minimum | Use a laptop-friendly default and smaller responsive minimum |

### 2.3 Security and reliability features to preserve

The source already contains useful controls. Treat these as compatibility requirements:

- API keys are referenced through `secret_ref`; do not move raw keys into `config.toml`.
- Parser limits, sanitization and URL checks must remain active.
- Logs and exported diagnostics must redact credentials and personal page content.
- CDP must bind to `127.0.0.1`, not a public interface.
- Use a dedicated browser profile; never attach to the user's normal profile.
- Keep custom templates as data substitution, not executable user code.
- Preserve request timeouts, response limits, cancellation tokens and provider concurrency caps.
- Preserve JSON import/export when a browser is missing or incompatible.

### 2.4 Baseline before touching code

Create a `docs/engineering/BASELINE.md` that records:

- Existing pages, user flows and public configuration keys.
- Current Windows build/test result from the supplied CI.
- Current Linux compile errors before the port.
- Release binary size and dependency list.
- Runtime RSS/CPU if the application can run on a reference Windows/Linux machine.
- Existing storage schema and config version.
- Known shutdown, browser-process and popup update behavior.

Do not delete this baseline after optimization. It is the comparison point for all later claims.

---

## 03 — Linux architecture and platform integration

### 3.1 Platform module boundary

Create one platform layer and keep `cfg(target_os = ...)` out of domain logic and page rendering.

```text
crates/
  genio-platform/
    Cargo.toml
    src/
      lib.rs
      paths.rs
      instance_lock.rs
      autostart.rs
      secret_store.rs
      browser_discovery.rs
      process.rs
```

Public contracts should be small and testable:

```rust
pub trait PlatformServices: Send + Sync {
    fn app_paths(&self) -> &AppPaths;
    fn create_secret_store(&self) -> Arc<dyn SecretStore>;
    fn discover_browsers(&self) -> Result<Vec<BrowserInfo>, PlatformError>;
}

pub fn acquire_single_instance_lock() -> Result<SingleInstanceGuard, PlatformError>;
pub fn set_autostart(enabled: bool) -> Result<(), PlatformError>;
```

This is an architectural sketch, not code to paste blindly. Fit the final trait shape to the existing `SecretStore` and controller lifecycle after reviewing all call sites.

**Dependency direction:** `genio-domain` must never depend on Linux or Windows crates. `genio-application` depends on abstractions. `genio-platform` owns OS-specific implementations. The UI consumes application capabilities, not `std::process` or secret-store implementation types.

### 3.2 XDG directory map

Honor the XDG environment variables. Resolve a base directory only when it is absolute; if a variable is invalid or empty, fall back to the documented default.

| Purpose | Default | What belongs here |
|---|---|---|
| Config | `~/.config/genio/` | `config.toml`, appearance and startup preferences |
| Data | `~/.local/share/genio/` | SQLite database and durable user data |
| State | `~/.local/state/genio/` | Logs, diagnostic state and crash metadata |
| Cache | `~/.cache/genio/` | Temporary downloaded or derived cache data |
| Browser profile | `~/.local/share/genio/browser-profile/` | Dedicated CDP profile, never user browser data |
| Runtime lock | `$XDG_RUNTIME_DIR/genio/` | Single-instance lock and short-lived sockets |
| Autostart | `~/.config/autostart/genio.desktop` | User-level desktop autostart entry |

Rules:

- Use `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` when valid.
- Set private application directories to owner-only permissions where practical (`0700`) and files to `0600`.
- Never write the database, config or logs beside the executable.
- Never require `sudo` to create or migrate normal user data.
- Never remove user data as a side effect of package uninstall.

### 3.3 Linux Secret Service

Use `keyring` with the Linux Secret Service backend. Validate the exact backend feature against the resolved version rather than blindly copying feature names from a draft. Mint desktops may use GNOME Keyring or another Secret Service implementation; service availability and unlock state must be detected at runtime.

Required behavior:

1. `AppController` receives a `SecretStore` implementation through dependency injection.
2. Windows continues to use Windows Credential Manager.
3. Linux uses Secret Service / D-Bus.
4. Tests use `InMemorySecretStore`; this is a test dependency, never a silent production fallback.
5. Keyring operations run off the egui frame thread.
6. Missing/locked keyring creates a recoverable `SecretsUnavailable` state, not a crash.
7. The user can retry after unlocking the desktop keyring.
8. No API key is written to TOML, SQLite, logs, crash reports or export bundles.

### 3.4 Single-instance locking

Use a kernel-managed advisory lock, not “does a lock file exist?” logic.

- Prefer a maintained crate with clear Unix behavior, or a small reviewed `flock` implementation.
- Keep the lock descriptor alive inside `SingleInstanceGuard` for the entire app lifetime.
- Put the lock under `$XDG_RUNTIME_DIR/genio/` where available; otherwise use a private state location.
- A stale lock file after a crash must not prevent launch; the kernel releases the lock.
- Test concurrent starts, process exit, forced kill, stale file and different user sessions.

### 3.5 Chromium / CDP layer

Rename `WindowsCdpBrowserAdapter` to `CdpBrowserAdapter` or `ChromiumCdpBrowserAdapter`.

Linux browser discovery candidates:

- `google-chrome`, `google-chrome-stable`
- `chromium`, `chromium-browser`
- `microsoft-edge`, `microsoft-edge-stable`
- `brave-browser`, `brave-browser-stable`

Rules:

- Discover from `PATH` and known package locations; verify the executable is runnable.
- Store the selected executable as a user preference, but revalidate it on startup.
- Firefox must not be listed as supported unless a Firefox-specific capture adapter is implemented and tested.
- Use a dedicated profile directory owned by GENIO.
- Bind DevTools only to `127.0.0.1`.
- Never add `--no-sandbox` as a workaround.
- Never use the user's ordinary browser profile.
- Preserve domain allowlists, timeout, URL redaction, payload-size caps and cancellation.
- Stop the browser process tree that GENIO launched without killing unrelated browser instances.

**CDP port race:** the current design reserves a port and then releases it before browser startup, leaving a race. Prefer Chromium's `--remote-debugging-port=0` plus bounded reading of `DevToolsActivePort` in the dedicated profile. Add retry, timeout and cancellation. If the final Chromium build cannot support this flow, document and test the remaining reservation race.

**Unix child cleanup:** launch the owned browser in a dedicated process group/session. On shutdown, terminate only that process group, wait with a bound, then escalate if necessary. Test abnormal browser exit and app crash/restart.

### 3.6 Runtime/thread model

The current executable creates four Tokio worker threads. For a dual-core i5-5200U target, start by benchmarking two workers against four; do not hard-code a lower count without checking network throughput and job latency.

Recommended low-resource defaults:

| Setting | Low-resource default | Upper bound / policy |
|---|---|---|
| Tokio workers | 2 | Configurable only if profiling supports it |
| Simultaneous analysis jobs | 1 | Bounded by existing cancellation/provider limits |
| SQLite writers | 1 actor | Never create a writer per screen or frame |
| HTTP clients | Reuse one client per provider/config context | Do not recreate for every request |
| Event channels | Bounded | Define an overflow policy; do not silently grow queues |
| UI snapshot | Immutable snapshot / `Arc` where practical | Never hold a DB or controller lock while drawing |
| Diagnostics | Lazy load + paging | Avoid materializing the full log/history list |

### 3.7 Shutdown state machine

Replace `rt.block_on()` inside the UI update path with an explicit state machine:

```text
Running
  ├─ close requested + no active tasks ──> ShuttingDown
  └─ close requested + active tasks ─────> ConfirmShutdown
                                              ├─ keep open ──> Running
                                              └─ cancel + close ──> ShuttingDown
ShuttingDown
  ├─ cancel capture/jobs
  ├─ stop GENIO-owned browser process group
  ├─ flush storage and logs
  ├─ release lock
  └─ send native close command ──────────> Closed
```

The UI must stay responsive while shutdown runs. Show a small progress message only when shutdown takes long enough to be visible. Use a timeout and report any child process that could not be stopped cleanly.

---

## 04 — Premium desktop design system

### 4.1 Visual direction

**Style:** graphite / midnight, refined, calm, crisp and compact. Premium quality should come from alignment, hierarchy, contrast, microcopy, icon consistency and predictable interactions—not from a pile of gradients and glass effects.

The app should look like a carefully designed Linux productivity tool, not a generic admin template or gaming overlay.

### 4.2 Color tokens

Use semantic tokens rather than scattering raw color values across page code.

**Dark theme — “Graphite Night”**

| Token | Value | Purpose |
|---|---|---|
| `bg.canvas` | `#0B0F14` | Main window background |
| `bg.sidebar` | `#0E141D` | Sidebar |
| `surface.1` | `#121B27` | Main card |
| `surface.2` | `#182434` | Raised card / menu |
| `surface.3` | `#202E40` | Selected / hovered surface |
| `border.subtle` | `#253448` | Dividers and card edges |
| `text.primary` | `#F2F6FC` | Main text |
| `text.secondary` | `#A5B2C4` | Supporting text |
| `text.disabled` | `#68778B` | Disabled labels |
| `accent.primary` | `#55C7E8` | Primary action / active navigation |
| `accent.secondary` | `#8C9CF7` | Secondary emphasis, used sparingly |
| `status.success` | `#4BCB91` | Ready / completed |
| `status.warning` | `#E8B45C` | Needs review |
| `status.danger` | `#F17882` | Error / destructive |

**Light theme — “Cloud Paper”**

| Token | Value | Purpose |
|---|---|---|
| `bg.canvas` | `#F3F6FA` | Main background |
| `bg.sidebar` | `#EAF0F6` | Sidebar |
| `surface.1` | `#FFFFFF` | Main card |
| `surface.2` | `#F8FAFD` | Raised panel |
| `surface.3` | `#EDF3F9` | Selected / hover surface |
| `border.subtle` | `#D7E1EC` | Dividers |
| `text.primary` | `#152236` | Main text |
| `text.secondary` | `#53657C` | Supporting text |
| `text.disabled` | `#8795A7` | Disabled labels |
| `accent.primary` | `#087FA5` | Primary action |
| `accent.secondary` | `#566AD6` | Secondary emphasis |
| `status.success` | `#147C55` | Ready / completed |
| `status.warning` | `#8B5A0B` | Needs review |
| `status.danger` | `#B42335` | Error / destructive |

Do not assume every color above meets contrast requirements on every surface. Run contrast checks for all text/button combinations before sign-off. Keep semantic colors consistent across themes.

### 4.3 Spacing, radius and elevation

| Token family | Values |
|---|---|
| Spacing | 4 / 8 / 12 / 16 / 20 / 24 / 32 px |
| Control height | 30 / 34 / 38 px (small / default / prominent) |
| Card radius | 10 / 12 px |
| Modal radius | 14 px |
| Small badge radius | 999 px |
| Border | 1 px, low contrast |
| Shadow | One soft elevation layer only; no stacked neon glows |

Use consistent alignment on an 8 px grid. Use 4 px only for micro-adjustments such as icon-to-label spacing.

### 4.4 Typography and icons

- Primary: use system sans-serif fallback first; prefer Inter/Noto Sans when available.
- Monospace: use system monospace or JetBrains Mono only for IDs, logs, JSON and diagnostics.
- Avoid bundling multiple font families or large variable-font files unless visual QA proves they are necessary.
- Main page title: 20–22 px equivalent; section title: 15–17 px; body: 13–14 px; helper text: 11–12 px.
- Keep a minimum comfortable scale at 100% and verify 90%, 110%, 125% UI scaling.
- Use one consistent outline icon family. Do not use emoji as core navigation or status icons.
- Icon boxes should be 16–20 px in controls and 18–22 px in navigation; align optically with text.
- Tooltips must provide labels for icon-only controls.

### 4.5 Main window composition

**Default window:** around 1180×740. **Preferred minimum:** 900×560. Verify all required controls at 1024×600 and 1366×768. Never clip the primary Start/Stop, Save, Cancel or Copy actions.

```text
┌────────────────────────────────────────────────────────────────────┐
│  GENIO  /  Workspace                         Provider  ● Ready  ⋯  │
├────────────────┬───────────────────────────────────────────────────┤
│                │  Overview                                          │
│  Overview      │  A concise status line and one primary action       │
│  Capture       │  ┌──────────────────────────┐ ┌───────────────────┐ │
│  Questions     │  │ Capture / current task   │ │ Provider status  │ │
│  Answers       │  │ Start / Stop              │ │ Last activity     │ │
│  History       │  └──────────────────────────┘ └───────────────────┘ │
│                │  ┌───────────────────────────────────────────────┐ │
│  AI Providers  │  │ Recent activity / recent exam                 │ │
│  Diagnostics   │  │ Clear rows, restrained status, useful actions  │ │
│  Settings      │  └───────────────────────────────────────────────┘ │
│                │                                                   │
│  v0.x · Help   │                                  Status / updates │
└────────────────┴───────────────────────────────────────────────────┘
```

Layout rules:

- Sidebar: 196–220 px expanded; around 60 px collapsed.
- Top bar: 48–54 px; no second unnecessary toolbar row.
- Content padding: 20–24 px on wide screens, 12–16 px on compact screens.
- Main content uses a clear 2-column or single-column layout, not an arbitrary grid of cards.
- Use a sticky context/action area only where it reduces repeated scrolling.
- Do not display the same “Ready” state in three places at once.
- Keep app version/help/diagnostic entry discoverable but visually quiet.

### 4.6 Page-by-page design specification

| Page | Main hierarchy | Required behavior | Avoid |
|---|---|---|---|
| Overview | Capture status → primary action → provider health → recent activity | Clear next step, no unnecessary charts | Large decorative metrics |
| Capture | Browser selector → connection state → Start/Stop → event feed → JSON import | One obvious active/inactive state; recovery when browser missing | Multiple competing buttons |
| Questions | Search/filter → question list → selected question detail | Keyboard navigation, lazy detail rendering, review filter | Rendering huge lists every frame |
| Answers | Quick answer board → copy action → validity/review state → details | Copy one/all, clear invalid state, preserve useful keyboard access | Dense JSON by default |
| History | Search → filters → paged rows → selected record | Pagination and confirmation for bulk delete | Loading the entire database on open |
| AI Providers | Provider list → selected provider editor → connection test | Mask key, show last test result, explain Secret Service failure | Showing secrets after save |
| Diagnostics | Health summary → component checks → redacted logs → export | Lazy load, copy/export with preview | Raw tokens, unbounded log text |
| Settings | Appearance → Capture → Performance → Storage → Startup → About | Clear defaults, safe reset, imported config preview | One endless settings page |

### 4.7 Shared component library

Create reusable components in `genio-ui` and enforce consistent states.

| Component | Variants / states | Interaction requirement |
|---|---|---|
| `Button` | primary, secondary, ghost, danger; idle/hover/focus/disabled/busy | One clear focus ring; busy state prevents duplicate submission |
| `IconButton` | default/quiet/danger | Tooltip and accessible label always present |
| `TextField` | normal/invalid/disabled/password | Inline validation; secret fields masked |
| `SelectField` | closed/open/disabled | Keyboard arrows, Escape and Enter |
| `StatusBadge` | ready/running/warning/error/idle | Text label plus color; never color alone |
| `Card` | flat/raised/interactive | Same radius and border tokens |
| `ModalFrame` | standard/confirm/destructive | Focus management, Escape policy and predictable button order |
| `ToastHost` | success/info/warning/error | Max 3 visible; auto-dismiss; never hide persistent errors prematurely |
| `ContextMenu` | standard/destructive | Dismiss on outside click and Escape |
| `EmptyState` | no data/no browser/no provider/no results | Explain the next useful action |
| `LoadingState` | inline/page/operation | Avoid endless decorative skeleton animation |

### 4.8 Popup, modal and notification behavior

- Use a dimmed overlay, not a blurred/animated backdrop.
- Keep one active modal at a time except for a deliberate nested confirmation flow.
- Use a bounded modal width, predictable title/body/footer structure and clear button grouping.
- Escape closes non-destructive dialogs. Destructive dialogs require explicit confirmation.
- Focus should enter the modal on open and return to the invoking control on close.
- Do not place Delete and Confirm next to each other with identical emphasis.
- Toast text should say what happened and, where appropriate, how to recover.
- Progress UI should update in place without rebuilding the surrounding screen.
- Never block the UI waiting for D-Bus, keyring, network, SQLite or child-process exit.

### 4.9 Motion and micro-interaction system

The app should feel responsive, not animated for animation's sake.

| Token | Duration | Use |
|---|---:|---|
| `motion.fast` | 90–120 ms | Hover/focus, icon/button feedback |
| `motion.normal` | 130–170 ms | Modal, dropdown, compact/expanded popup |
| `motion.slow` | 190–230 ms | Page/layout transitions only when useful |
| `motion.none` | 0 ms | Reduce Motion / low-power fallback |

Rules:

- Animate opacity and small transforms only.
- No full-window blur, animated background gradients, large parallax or infinite glow.
- No animation should be required to understand status or progress.
- Respect `prefers-reduced-motion` in the browser popup and the app's Reduce Motion setting in the desktop UI.
- Avoid animating height when it causes repeated layout of long question lists.
- Test at 60 Hz and on software rendering; no stutter should be introduced for decoration.

### 4.10 Accessibility and localization

- Keyboard access for every primary workflow.
- Visible focus indicator with sufficient contrast.
- Status must use text/icon as well as color.
- Main text contrast target: 4.5:1 for normal text, 3:1 for large text and UI components where applicable.
- Vietnamese and English labels must fit without clipping; test longer Vietnamese strings.
- Use locale-aware number/date formatting where dates are shown.
- Keep technical terms such as CDP, API, JSON and provider names unchanged where translation would reduce clarity.

---

## 05 — Browser popup redesign and DOM performance

### 5.1 Keep the existing strengths

Keep Shadow DOM isolation, safe DOM construction and lazy media creation. Captured page text must continue to be inserted with `textContent` or safe DOM nodes. Never interpolate untrusted page text into `innerHTML`.

### 5.2 New popup structure

```text
Compact mode
┌───────────────────────────────────┐
│  GENIO  ● Listening          ＋   │
└───────────────────────────────────┘

Expanded mode
┌────────────────────────────────────────────┐
│  GENIO  ● Solving  12/18             —  ⋯  │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━  │
│  Exam title / short status                  │
│  [All] [Needs review]                       │
│  ┌────────────────────────────────────────┐ │
│  │ Q1  ·  answer / state                  │ │
│  │ Compact result text                    │ │
│  │ Copy                         Details   │ │
│  └────────────────────────────────────────┘ │
│  ┌────────────────────────────────────────┐ │
│  │ Q2  ·  answer / state                  │ │
│  └────────────────────────────────────────┘ │
│  Copy all                 Open GENIO       │
└────────────────────────────────────────────┘
```

Use a compact pill for listening/idle. Expand only when there is useful content or the user requests it. Keep the expanded panel within the viewport and preserve its position on resize/navigation.

### 5.3 Popup layout and sizing

- Default expanded width: 360–420 px; maximum 480 px where viewport space allows.
- Compact mode: content-sized pill, around 42–48 px high.
- Use `max-width: calc(100vw - 24px)` and a safe edge inset.
- Limit panel height to a viewport-relative maximum and allow internal scrolling.
- Keep header controls visible while the question list scrolls.
- Preserve scroll position and expanded/collapsed preference across state updates.
- Drag only from the header; use Pointer Events and pointer capture.
- Support mouse and touch; clean up listeners on unmount/navigation.

### 5.4 Visual cost reductions

Remove:

- `backdrop-filter: blur(20px)` and `-webkit-backdrop-filter`.
- Perpetual `ready-glow` / `solving-glow` halo layers.
- Multiple large box shadows and saturated animated gradients.
- Unnecessary width/height animation on every state update.

Replace with:

- One mostly opaque surface.
- One subtle border.
- One restrained shadow.
- A small status indicator whose color changes only when status changes.
- Short opacity/transform transition on explicit user interactions.

### 5.5 Replace full rebuild with keyed partial rendering

The current `setState(next)` stores state and calls `render()`. The current render flow clears `subEl`, `navEl` and `bodyEl`, then rebuilds those sections. This means a progress-only update can recreate all question cards and event listeners.

Implement a keyed renderer:

```text
setState(next)
  ├─ normalize incoming state
  ├─ compare top-level status / title / progress
  ├─ update header and progress only when changed
  ├─ compare question IDs and question versions
  │    ├─ unchanged question → keep existing DOM node
  │    ├─ changed question → patch that card
  │    └─ new/removed question → add/remove keyed node
  └─ preserve active card, focus and scroll position
```

Recommended internal shape:

- `Map<QuestionId, HTMLElement>` for existing question cards.
- Stable question key from the source exam/question identity, not array position alone.
- A normalized state snapshot to avoid repeated deep work on identical updates.
- Separate functions: `updateHeader`, `updateProgress`, `updateSummary`, `updateNavigation`, `patchQuestionCard`, `removeQuestionCard`.
- Event delegation on the popup root for repeated card actions where possible.
- Build initial/new cards in a `DocumentFragment`, then attach in one batch.
- Update only changed fields; never replace an unchanged question subtree.

### 5.6 Update throttling and memory

- Coalesce incoming CDP state messages and paint at most once per animation frame.
- Drop stale progress-only updates when a newer state supersedes them.
- Do not drop state transitions that change exam identity or error/ready status.
- Bound mounted question cards for very large sets; use a simple virtualized window only if profiling proves it is needed.
- Keep only the current exam plus the minimal state needed for navigation.
- Revoke object URLs and release media references when closing a media preview.
- Lazy-load images/audio only on explicit user action.
- Validate URLs: allow HTTPS by default; allow HTTP only if existing policy explicitly permits it; reject `file:`, `data:`, `javascript:` and unknown schemes.

### 5.7 Popup test fixtures

Create fixtures for:

- Listening with no exam.
- Solving with progress only.
- Ready with all answers.
- Error state and recovery.
- One question, 20 questions and a large exam fixture.
- Invalid answer needing review.
- Long Vietnamese question/answer text.
- Media URL with allowed and rejected schemes.
- Repeated identical `setState()` calls.
- Rapid progress updates and exam switch while the popup is expanded.

Acceptance: progress-only updates do not replace question-card nodes; repeated identical state does not trigger a full redraw; scroll/focus remain stable.

---

## 06 — Performance and low-memory engineering

### 6.1 Renderer decision process

Start with a minimal-feature Glow/OpenGL build and compare it against the current WGPU-default build on the X250. Do not assume Glow always uses less RAM or performs better; compare startup, idle RSS, CPU, frame pacing and GPU compatibility.

Build-feature policy:

- Disable unused `eframe` default features explicitly.
- Enable only the required renderer/window backends and features.
- Keep X11 and Wayland support if both are in the compatibility matrix.
- Do not include WGPU in the low-resource profile unless a required device/session fails the Glow path and the separate build is justified.
- Record the exact feature graph with `cargo tree -e features -i eframe` and `cargo tree -e features -i wgpu`.

### 6.2 UI rendering budget

- Static screens should repaint on input/state events, not on a permanent timer.
- During analysis, request repaint when meaningful progress changes; cap visual updates around 10–15 Hz unless higher frequency is measurably useful.
- During passive capture, use event notifications plus a slow safety refresh, not a tight polling loop.
- Do not clone large question/history vectors on every frame.
- Do not hold mutex/RwLock guards while rendering.
- Load page details and diagnostic logs only when the user opens them.
- Avoid thousands of egui widgets for large histories; page and filter them.

### 6.3 Runtime and task budget

- Start with two Tokio workers on the target dual-core laptop; benchmark two versus four.
- Default to one active AI analysis job on low-resource hardware.
- Bound all channels and queues; define explicit full-queue behavior.
- Reuse HTTP clients and SQLite connections/actors.
- Keep browser capture payload and media references bounded.
- Put filesystem, process, D-Bus, keyring and network operations on background tasks.
- Use cancellation tokens for capture, provider calls and shutdown.
- Do not embed or preload a local AI model.

### 6.4 Acceptance performance budgets

These are **targets**, not measurements. Report the exact device, desktop environment, session type, test duration and measurement method with each result.

| Metric | Target on X250-class hardware | Measurement |
|---|---:|---|
| Idle GENIO process RSS | ≤ 80 MB | `/proc/<pid>/status` and `smem` if available |
| Capture active, no AI job | ≤ 105 MB | 5-minute stable capture |
| One analysis job | ≤ 130 MB excluding browser process | 5-minute representative job |
| Idle CPU | < 1% average after warm-up | 60-second sample |
| UI frame responsiveness | No visible freeze during background work | Manual + trace |
| Startup | Aim for < 3 seconds to usable window | 5 cold launches, median and p95 |
| Shutdown | No UI-thread blocking; owned browser exits cleanly | 10 repeated close cycles |
| Soak stability | No unbounded app RSS growth | 30-minute capture + repeated popup/dialog actions |
| Popup | No full-card rebuild for progress-only updates | DOM node identity test |

**Memory accounting:** report GENIO RSS separately from Chromium/Chrome/Edge processes. Provide both app-only and whole-session figures where possible. Do not hide browser memory behind an app-only headline.

### 6.5 Profiling workflow

Use the lightest tool that answers the question:

| Question | Tool / command |
|---|---|
| App memory | `grep -E 'VmRSS|VmHWM' /proc/$PID/status` |
| Process CPU | `ps -p "$PID" -o %cpu,%mem,rss,etime,cmd` |
| Whole process tree | `pstree -ap "$PID"` |
| Binary dependencies | `ldd target/release/genio` |
| Cargo feature graph | `cargo tree -e features` |
| Build size | `stat -c '%s' target/release/genio` |
| Heap allocation investigation | `heaptrack` only after reproducible growth is found |
| CPU hotspot investigation | `perf` where available and permitted |
| System-level impact | `free -h`, `vmstat`, and browser process RSS |

For each optimization, capture before/after results with the same test fixture. Reject changes that reduce a headline number but worsen input latency, crash rate, security or browser cleanup.

### 6.6 Low-memory mode

Add a user-visible **Low Resource Mode** only if the normal profile cannot meet target hardware behavior. It should change a small set of explicit preferences:

- Disable nonessential motion.
- Reduce UI refresh frequency while idle.
- Restrict concurrent analysis jobs to one.
- Reduce history page size and log buffer size.
- Avoid preloading media and expanded details.

Do not hide core features or silently lower answer quality. Keep the setting explainable and reversible.

---

## 07 — Data safety, browser security and reliability

### 7.1 Configuration migration

- Preserve `CURRENT_CONFIG_VERSION` and use explicit migration functions.
- Add `start_on_login`; migrate the old `start_with_windows` field without breaking deserialization.
- Preserve provider IDs, `secret_ref`, UI language, theme, domain allowlist and analysis preferences.
- Keep the backup-first behavior when config parsing fails.
- Add an export path for Windows-to-Linux migration; strip all secrets from exports.
- Never scan unrelated directories and import a random database automatically.
- Provide a dry-run preview before replacing current configuration.

### 7.2 Data backup and recovery

- Before schema migration, create a database backup using SQLite's supported backup mechanism or a safe closed-database copy.
- Keep the previous config as a timestamped backup when migration succeeds.
- On migration failure, preserve the original files and show recovery instructions.
- Add a diagnostics action to reveal the XDG paths without exposing contents.
- Do not silently delete “old” data based only on file age.

### 7.3 Logging and diagnostics

- Use XDG state path for logs.
- Rotate logs by size and count; cap in-memory ring buffer.
- Redact API keys, authorization headers, cookies, page tokens and captured personal text.
- Provide a preview before diagnostics export.
- Include app version, OS, desktop/session, renderer, browser version and sanitized error summaries.
- Exclude SQLite database, browser profile, credential store and raw capture dumps from diagnostics by default.

### 7.4 File picker / desktop portals

Keep `rfd` unless a verified Mint issue requires a replacement. Validate the chosen `rfd` backend for X11 and Wayland. Prefer XDG Desktop Portal behavior where supported. Document package requirements and fallback behavior; keep paste/import JSON available if a picker is unavailable.

### 7.5 Failure-state design

| Failure | User-facing result | Recovery |
|---|---|---|
| Secret Service unavailable | “Secure key storage is unavailable” with no false success | Unlock/install desktop keyring, retry |
| Browser not detected | Supported browser list + detected executables | Select executable or import JSON |
| CDP startup timeout | Clear timeout state, redacted diagnostics | Retry or restart owned browser |
| Browser exits unexpectedly | Capture stops safely; no orphan task | Restart browser/capture |
| Database busy | Nonblocking status and retry | Queue/retry with bounded delay |
| Database corruption | Preserve original DB; recovery option | Restore backup / export diagnostics |
| File picker unavailable | Explain desktop portal issue | Paste JSON or install recommended portal backend |
| App close during job | Ask to cancel or keep open | Asynchronous cancellation/shutdown |

---

## 08 — Linux packaging and distribution

### 8.1 Primary package: `.deb`

Create a Debian package for amd64. Use `cargo-deb` after the app crate contains complete package metadata and install assets.

Before enabling packaging, rename the installed executable cleanly without renaming the Rust crate itself: add an explicit `[[bin]]` entry in `crates/genio-app/Cargo.toml` with `name = "genio"` and `path = "src/main.rs"`. The workspace package remains `genio-app`; the user-facing executable and desktop command become `genio`. Update CI and `Exec=` consistently.

Illustrative package metadata (the paths and maintainer fields must be verified against the final repository layout):

```toml
[[bin]]
name = "genio"
path = "src/main.rs"

[package.metadata.deb]
name = "genio"
section = "utils"
priority = "optional"
maintainer = "GENIO Maintainers <maintainers@example.invalid>"
license-file = ["../../LICENSE", "0"]
assets = [
  ["target/release/genio", "usr/bin/genio", "755"],
  ["packaging/linux/genio.desktop", "usr/share/applications/genio.desktop", "644"],
  ["assets/icons/genio-256.png", "usr/share/icons/hicolor/256x256/apps/genio.png", "644"],
]
```

Replace the placeholder maintainer address before publishing. Add a real MIT `LICENSE` file to the repository; the supplied ZIP currently has third-party notices but no root `LICENSE` file.

Recommended package content:

```text
/usr/bin/genio
/usr/share/applications/genio.desktop
/usr/share/icons/hicolor/32x32/apps/genio.png
/usr/share/icons/hicolor/64x64/apps/genio.png
/usr/share/icons/hicolor/128x128/apps/genio.png
/usr/share/icons/hicolor/256x256/apps/genio.png
/usr/share/doc/genio/copyright
/usr/share/doc/genio/changelog.gz
```

Required packaging work:

- Add Linux icon variants; avoid shipping an ICO-only Windows asset.
- Add a desktop entry with `Exec=genio`, icon name, category, startup notification and safe launch behavior.
- Add a valid package name, maintainer, description, license and dependency metadata.
- Set an appropriate menu category such as Utility / Education based on product purpose.
- Ensure install/upgrade/uninstall does not remove `~/.config/genio` or `~/.local/share/genio`.
- Test `apt install ./genio_*.deb`, upgrade from previous version and uninstall while keeping user data.

### 8.2 Portable `.tar.gz`

Build a secondary portable bundle containing:

- `genio` executable.
- README and quick-start instructions.
- License and third-party notices.
- Optional `run-genio.sh` wrapper only if required; it must not mutate system configuration.

The portable archive is not a substitute for `.deb` dependency metadata. Document any required system packages.

### 8.3 AppImage / Flatpak policy

- AppImage is optional after `.deb` is stable. Validate Secret Service, D-Bus, CDP and browser discovery before claiming full support.
- Flatpak is not a first milestone. It can complicate access to installed Chromium browsers, native CDP integration, host keyring and file dialogs. Revisit only with a concrete portal/permission design.

### 8.4 Runtime dependency audit

Run `ldd` on the release binary and install the `.deb` in a clean Mint VM. Package only required runtime libraries through system dependencies; do not blindly bundle core desktop libraries. Record the chosen OpenGL/window backend requirements in the package metadata and troubleshooting page.

---

## 09 — GitHub Actions: build, test, package and release

### 9.1 Existing CI state and migration rule

The supplied `.github/workflows/ci.yml` is Windows-only. It installs Rust on `windows-latest`, runs Clippy/tests, builds `genio-app.exe` and packages an Inno Setup installer. Keep this workflow running during the Linux port so Windows behavior does not regress.

**Do not enable Linux CI as a required PR check before Phase 1 has made the workspace Linux-compilable.** At the moment, Linux compilation is expected to fail because the source contains unconditional Windows types/dependencies and Windows path initialization. Introduce the Linux workflow on the port branch, fix it, then mark it required.

### 9.2 Workflow architecture

```text
Pull Request / Push
        │
        ├── hygiene + formatting
        │
        ├── clippy + Rust tests (Linux)
        │
        ├── Linux release build
        │      ├── GUI smoke under Xvfb / software OpenGL
        │      ├── build .deb
        │      ├── build portable .tar.gz
        │      └── SHA-256 + upload artifacts
        │
        └── existing Windows CI (keep until cross-platform release is proven)

Version tag vX.Y.Z
        │
        ├── locked build + tests
        ├── Linux packages + checksums
        ├── Windows installer (existing pipeline)
        └── GitHub Release assets
```

### 9.3 CI policy

- Use least-privilege `permissions` (`contents: read` for CI; `contents: write` only for tag release).
- Use `concurrency` with `cancel-in-progress` for redundant PR runs.
- Use `Cargo.lock` and `--locked` for all release and CI commands.
- Pin GitHub actions to verified full commit SHAs for release/security-sensitive workflows; include a version comment beside the SHA.
- Never expose release secrets to pull-request builds.
- Cache Cargo registry, git sources and `target/` using keys that include OS, architecture, Rust toolchain and lockfile/manifest hash.
- Keep Linux and Windows caches separate.
- Set `timeout-minutes` to avoid hung CI jobs.
- Upload logs, test reports and release packages as workflow artifacts with clear names and finite retention.
- Keep one stable Rust toolchain in required CI; test beta separately as a scheduled non-blocking canary if useful.
- Add Dependabot for Cargo and GitHub Actions updates.

### 9.4 GitHub Actions versions checked for this plan

As of 2026-12-25, the references below show current supported major/minor lines used in the templates:

| Action | Version used | Purpose |
|---|---|---|
| `actions/checkout` | v7.0.1 (SHA-pinned in template) | Checkout source |
| `actions/cache` | v6.1.0 (SHA-pinned in template) | Cargo cache |
| `actions/upload-artifact` | v7.0.2 (SHA-pinned in template) | Upload build artifacts |

References: [checkout releases](https://github.com/actions/checkout/releases), [cache documentation and versions](https://github.com/actions/cache), [upload-artifact releases](https://github.com/actions/upload-artifact/releases), [GitHub's Rust Actions guide](https://docs.github.com/en/actions/tutorials/build-and-test-code/rust).

### 9.5 Required Linux runner dependencies

Use `ubuntu-24.04` as the initial build host to establish an older Noble-compatible userspace baseline for Mint 22.x while remaining forward-compatible with newer Mint base libraries. Validate the final `.deb` on both Mint 22.3 and Mint 27 desktop installs.

Initial native build dependency set to verify against the final Cargo feature graph:

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config curl git ca-certificates \
  libssl-dev libdbus-1-dev libasound2-dev \
  libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libx11-dev libxrandr-dev libxi-dev libxcursor-dev libxinerama-dev \
  libwayland-dev libegl1-mesa-dev libgl1-mesa-dev \
  xvfb xauth mesa-utils dpkg-dev
```

This is a starting dependency set, not a claim that every package remains required after renderer/backend feature selection. Trim the final set based on clean builds and runtime dependency inspection.

### 9.6 Required CI checks

| Check | Command / method | When |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | Every PR/push |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | Every PR/push |
| Tests | `cargo test --workspace --all-targets --locked` | Every PR/push |
| Linux release build | `cargo build --locked --release -p genio-app` | Every PR/push after Linux port |
| JS syntax | `node --check crates/genio-browser/src/popup.js` | Every Linux CI run |
| GUI smoke | GENIO CI smoke mode under Xvfb + llvmpipe | Every Linux build after smoke harness exists |
| Package metadata | `dpkg-deb --info` and `dpkg-deb --contents` | Every package build |
| Package install | Install `.deb` in clean Ubuntu/Mint test environment | Release / scheduled test |
| Runtime libraries | `ldd` and fail on unresolved `not found` | Every release build |
| Hygiene | `git diff --check`, reject committed secrets and build outputs | Every PR/push |
| Vulnerability review | `cargo audit` or an equivalent advisory check | Weekly and before release |
| Windows regression | Existing Windows CI | Every PR/push until Windows support is retired intentionally |

### 9.7 Linux CI workflow template

The ready-to-copy file is included in the companion ZIP at `.github/workflows/linux-ci.yml`. A separate `.github/workflows/security-audit.yml` checks RustSec advisories on a weekly schedule and on relevant source changes.

It is intended to be enabled **after** the Linux port compiles. It performs formatting, Clippy, tests, release build, GUI smoke, `.deb`/portable packaging, dependency inspection and artifact upload.

Important prerequisites before switching it to a required check:

- `Cargo.lock` is committed.
- Linux `genio-platform` / target-specific code exists.
- `genio --ci-smoke` is implemented as a safe, deterministic test mode that uses temporary directories and an in-memory secret store.
- `.deb` metadata and desktop/icon assets exist.
- Linux target dependencies have been verified on a clean Mint machine.

### 9.8 GUI smoke test design

A Rust compile success does not prove that the native window or OpenGL context can start. Implement `--ci-smoke` as a guarded diagnostic mode:

- Creates temporary XDG config/data/state/cache directories.
- Uses `InMemorySecretStore`; never reads or writes real user credentials.
- Does not discover or launch a browser.
- Does not call live AI providers or external APIs.
- Starts the real egui application with a deterministic fixture.
- Confirms the first frame rendered and required components initialized.
- Closes itself after a small bounded number of frames and exits with a nonzero code on failure.

Run it under `xvfb-run` with software rendering (`LIBGL_ALWAYS_SOFTWARE=1`). This checks basic window/context startup, not full visual quality. Visual acceptance still requires Mint Cinnamon/Xfce desktop testing.

### 9.9 Release workflow template

The companion ZIP includes `.github/workflows/linux-release.yml`:

- Triggers on `v*` tags and manual dispatch.
- Rebuilds from the locked dependency graph.
- Creates `.deb` and `.tar.gz` for x86_64.
- Runs package metadata, runtime dependency and checksum checks.
- Publishes release assets through the GitHub CLI using a narrowly scoped `GITHUB_TOKEN`.

Do not publish a tag if the CI run has failed. Do not publish AppImage until its keyring, browser and portal behavior has passed the same acceptance suite.

### 9.10 Dependency update automation

The companion ZIP includes `.github/dependabot.yml` for weekly updates to:

- Cargo dependencies at workspace root.
- GitHub Actions references.

Review updates in small groups. Do not auto-merge dependency updates that change the renderer, keyring backend, CDP or packaging stack without tests on Mint.

### 9.11 Use GitHub Actions efficiently

To keep builds fast and avoid wasting free CI minutes:

- Run one stable toolchain for required PR checks.
- Cache `~/.cargo/registry`, `~/.cargo/git`, `~/.cargo/bin` and `target/` with lockfile-sensitive keys.
- Do not build both debug and release binaries unless a test needs both.
- Keep Windows CI separate while the Linux port is unstable; consolidate only when both jobs are reliable.
- Use path filters for documentation-only changes only if doing so cannot accidentally skip release-critical files.
- Run expensive Mint compatibility / browser E2E tests on tag, schedule or manual dispatch rather than every trivial PR.
- Upload artifacts only when they are useful; keep retention finite (for example 7–14 days for CI, longer for releases).
- Never treat GitHub-hosted runner RSS as the X250 RAM benchmark. Use it only for regression detection on the same runner class.

---

## 10 — Validation and acceptance matrix

### 10.1 Automated tests

**Domain and storage**

- Config serialization/deserialization and legacy migration.
- Invalid/missing XDG variables and path precedence.
- Database migration, backup and recovery.
- Pagination/filter correctness and bounded query results.
- Secret redaction in logs, diagnostics and exported config.
- Parser maximum size, URL scheme and malformed JSON handling.

**Platform and lifecycle**

- Linux Secret Service unavailable/locked/success through an injectable test seam.
- Single-instance lock across two processes.
- Stale lock file after crash.
- Browser executable discovery through mocked PATH.
- Browser process group cleanup after normal and abnormal exit.
- Shutdown during capture, AI analysis, provider timeout and DB write.
- No blocking operation executed on the egui frame thread.

**Popup**

- Safe rendering of HTML-looking captured text.
- Partial update for progress-only state.
- Stable question nodes when values have not changed.
- Add/remove/update question by stable key.
- Long list, scroll preservation and review filtering.
- Reduced motion and viewport resize.
- Unsafe media URL rejection.

### 10.2 Manual desktop acceptance

Test fresh installs on actual Mint desktop sessions:

- Mint 27 Xfce X11.
- Mint 27 Cinnamon X11.
- Mint 22.3 Xfce X11.
- Mint 22.3 Cinnamon X11.
- Wayland sessions where offered by the selected release.

For each: first launch, keyring unlock/lock, browser detection, CDP capture, popup drag/resize, file dialog, config import/export, app close during active work, desktop menu launcher and autostart.

### 10.3 Browser acceptance

Test at least Chromium and Google Chrome. Test Edge and Brave when available. Verify:

- No CDP listener is exposed outside loopback.
- Popup injection works only on allowed domains.
- Popup is absent on unrelated domains.
- Browser navigation/fullscreen does not duplicate the popup.
- User position and collapsed/expanded preference remain stable.
- Question updates do not rebuild unchanged cards.
- Closing capture removes injected UI and stops only the GENIO-owned browser process.

### 10.4 Real-device benchmark report

Create `docs/benchmarks/linux-mint-x250.md` with:

- Exact Mint edition, desktop, session type, kernel and Mesa driver.
- CPU model, RAM and screen resolution.
- GENIO build hash and feature graph.
- Browser name/version and count of browser processes.
- Idle / capture / one-analysis RSS and CPU.
- Cold-start and shutdown timing.
- 30-minute soak-test memory samples.
- Known limitations and raw command outputs.

Never publish a benchmark without these conditions.

---

## 11 — Phased implementation roadmap

**Batch limit:** prefer 8–10 touched files maximum. Every phase ends with a reviewable diff, test report and explicit acceptance gate. Do not start the next phase merely because the previous patch compiles.

### Phase 0 — Baseline, branch and CI preparation

- [ ] Create a clean branch and tag the supplied baseline.
- [ ] Document all current pages and user-visible workflows.
- [ ] Confirm current Windows CI result.
- [ ] Add `docs/engineering/BASELINE.md`.
- [ ] Record all Windows-only identifiers and dependency references.
- [ ] Generate and commit `Cargo.lock` after validating the existing workspace.
- [ ] Create a data/config rollback plan.
- [ ] Keep existing Windows CI unchanged.

**Exit gate:** the current feature set, config schema and Windows build baseline are recorded. No behavior has been removed.

### Phase 1 — Make the workspace Linux-compilable

- [ ] Add `genio-platform` or isolated platform modules.
- [ ] Replace `default_windows()` call with platform-aware paths.
- [ ] Move `windows-sys` to Windows-only target dependencies.
- [ ] Replace direct Windows credential-store construction with injection.
- [ ] Add Linux single-instance lock.
- [ ] Keep Windows implementation working.
- [ ] Resolve exact Linux `keyring` / `eframe` Cargo features.
- [ ] Add the Linux workflow but do not mark it required until green.

**Exit gate:** `cargo check --workspace --locked` and `cargo build --release -p genio-app` pass on Linux and Windows.

### Phase 2 — Secret Service, XDG and persistence safety

- [ ] Implement XDG path resolver and path tests.
- [ ] Implement Linux Secret Service backend.
- [ ] Ensure keyring operations are asynchronous from the UI's perspective.
- [ ] Add degraded state for missing/locked keyring.
- [ ] Add config migration from the Windows startup key.
- [ ] Add database backup/recovery tests.
- [ ] Verify no secrets appear in logs/exports.

**Exit gate:** key save/read/delete works on a real Mint login session; no plaintext fallback exists.

### Phase 3 — Linux Chromium/CDP and process lifecycle

- [ ] Rename browser adapter without changing protocol behavior.
- [ ] Add executable discovery and user selection.
- [ ] Add dedicated Linux browser profile.
- [ ] Use `DevToolsActivePort` with bounded retry/cancellation where supported.
- [ ] Add process-group cleanup.
- [ ] Add capture retry/error states.
- [ ] Verify loopback binding and allowed-domain policy.

**Exit gate:** start/stop/restart works repeatedly; no orphan browser process or exposed CDP endpoint.

### Phase 4 — Desktop information architecture and design system

- [ ] Create semantic theme tokens for dark and light modes.
- [ ] Implement shared Button/Card/Field/Badge/Modal/Toast components.
- [ ] Update default window size and responsive minimum.
- [ ] Split page modules progressively.
- [ ] Redesign sidebar, top bar and Overview.
- [ ] Redesign Capture and AI Provider screens.
- [ ] Redesign Questions, Answers and History.
- [ ] Redesign Diagnostics and Settings.
- [ ] Add keyboard focus, tooltips and Vietnamese/English overflow tests.

**Exit gate:** all existing workflows remain available; no clipping at required resolutions; visual language is consistent.

### Phase 5 — Popup redesign and nonblocking lifecycle

- [ ] Remove blur and perpetual glow.
- [ ] Implement compact/expanded panel.
- [ ] Implement Pointer Events drag behavior.
- [ ] Replace global listener duplication with stable delegated listeners and cleanup.
- [ ] Add keyed partial renderer.
- [ ] Preserve scroll/focus on updates.
- [ ] Add large-exam fixture and media safeguards.
- [ ] Replace UI `rt.block_on()` shutdown path with state machine.
- [ ] Add GUI CI smoke mode and popup tests.

**Exit gate:** progress-only state patches only the status/progress controls; shutdown never blocks the UI thread; Xvfb smoke passes.

### Phase 6 — Linux packaging and desktop integration

- [ ] Add `.desktop` file and icon variants.
- [ ] Add `cargo-deb` metadata.
- [ ] Add autostart toggle.
- [ ] Produce `.deb` and portable `.tar.gz`.
- [ ] Validate clean install/upgrade/uninstall.
- [ ] Verify user data remains after uninstall.
- [ ] Add Linux troubleshooting and runtime dependency docs.
- [ ] Add SHA-256 checksums.

**Exit gate:** package installs and launches from menu on Mint 22.3 and 27; dependencies and desktop integration are correct.

### Phase 7 — GitHub Actions hardening and release automation

- [ ] Turn green Linux CI into a required PR check.
- [ ] Add full-SHA pinning for third-party actions.
- [ ] Add Dependabot Cargo and Actions groups.
- [ ] Add release workflow for version tags.
- [ ] Verify checksums after artifact download.
- [ ] Add vulnerability audit before release.
- [ ] Keep Windows build/test active until the cross-platform release is proven.

**Exit gate:** a version tag creates validated Linux release files and leaves the existing Windows release intact.

### Phase 8 — Real-device performance and compatibility certification

- [ ] Test Mint 27 Xfce and Cinnamon.
- [ ] Test Mint 22.3 Xfce and Cinnamon.
- [ ] Test X11 and available Wayland sessions.
- [ ] Test Chromium + Chrome; Edge/Brave where available.
- [ ] Run 30-minute capture soak test.
- [ ] Run repeated start/stop and shutdown cycles.
- [ ] Measure app-only and whole-session RSS/CPU separately.
- [ ] Compare Glow and WGPU only if both remain candidate builds.
- [ ] Resolve all P0/P1 reliability issues.
- [ ] Publish measured benchmark report.

**Exit gate:** no known credential/data-loss issue, no orphan process, all critical desktop/browser paths pass and performance claims are backed by measurements.

---

## 12 — Definition of done

GENIO Linux Mint Remake is complete only when all of the following are true:

- [ ] Fresh install on Mint 27 and Mint 22.3 works without compiling source.
- [ ] Xfce and Cinnamon desktop launches work.
- [ ] The app uses XDG directories and Linux Secret Service correctly.
- [ ] Existing provider profiles and user data migrate without silent loss.
- [ ] Linux CDP capture works with a supported Chromium-family browser.
- [ ] CDP remains loopback-only and browser profile is isolated.
- [ ] JSON import remains available without browser capture.
- [ ] Main UI and popup share a coherent premium design system.
- [ ] Modal, toast, dropdown and shutdown interactions are consistent and keyboard-usable.
- [ ] No blur-heavy or permanent animation is required for the visual design.
- [ ] No network, DB, keyring or process wait blocks the egui frame thread.
- [ ] CI runs formatting, Clippy, tests, Linux build, GUI smoke and package validation.
- [ ] CI preserves Windows regression coverage.
- [ ] Release artifacts include `.deb`, portable `.tar.gz` and SHA-256 checksums.
- [ ] RAM/CPU/startup/soak results are published from real X250-class hardware.
- [ ] Logs and diagnostics do not contain API keys, cookies or tokens.

---

## 13 — Coding-agent execution contract (Claude / Antigravity)

Use this document as the implementation source of truth.

### 13.1 Before editing

1. Read the complete workspace, not only the files named in this plan.
2. Trace every Windows-specific call site through all crates.
3. Map config/database compatibility and list current UI flows.
4. Confirm Cargo features from the actual resolved crate version.
5. Read the current `.github/workflows/ci.yml` before changing CI.
6. Produce a short implementation checklist for the next batch only.

### 13.2 Batch execution format

For each batch, report:

```text
Batch: Pn-Bm
Goal:
Files changed (<= 10 preferred):
Architecture decisions:
Compatibility impact:
Commands executed:
Test/build results:
Known failures / blockers:
Rollback point:
Acceptance gate:
```

### 13.3 Change discipline

- One concern per batch where possible.
- Do not mass-format unrelated files.
- Do not rename all crates in the same batch as the Linux port.
- Do not add a dependency without stating why it is needed, its feature set, binary/runtime cost and maintenance risk.
- Keep Windows compiling until a deliberate product decision retires it.
- Add regression tests alongside behavior changes.
- Use real code paths for CI smoke tests, but isolate filesystem, keyring and browser side effects.
- Keep generated screenshots and benchmark data out of source control unless intentionally documented.

### 13.4 Mandatory commands after code changes

Run the relevant subset after every batch and the full set before completing a phase:

```bash
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --locked --release -p genio-app
cargo tree -e features -i eframe
ldd target/release/genio
```

For package work:

```bash
cargo deb -p genio-app
 dpkg-deb --info target/debian/*.deb
 dpkg-deb --contents target/debian/*.deb
```

For GUI smoke after its test mode exists:

```bash
xvfb-run -a env LIBGL_ALWAYS_SOFTWARE=1 GENIO_CI_SMOKE=1 \
  target/release/genio --ci-smoke
```

### 13.5 Prohibited shortcuts

- No plaintext secret fallback.
- No `--no-sandbox` browser flag.
- No public CDP bind address.
- No `unwrap()` added to user-facing platform failure paths without justified invariant and test.
- No `block_on()` inside UI rendering/event callbacks.
- No `unsafe` code for performance without a measured need and a focused review.
- No “RAM optimized” claim based on binary size or `cargo build --release` alone.
- No broad UI deletion to make screenshots simpler.

---

## 14 — Risks and decisions requiring evidence

| Risk | Why it matters | Mitigation / decision gate |
|---|---|---|
| Glow may not be faster on every driver | Intel Mesa/old GPU behavior varies | Compare with current renderer on the actual X250 |
| Linux keyring feature/API differs by resolved `keyring` version | Incorrect features can block Linux compilation or runtime storage | Verify Cargo docs and test on real Mint Secret Service |
| Mint 27 base is newer than Mint 22.3 | A build linked against too-new glibc may fail on older Mint | Build against Noble/Ubuntu 24.04 baseline; test on both Mint releases |
| CDP startup race | Capture can fail intermittently | Use ephemeral port discovery and bounded retry |
| Wayland behavior differs from X11 | Window focus/position and file dialogs can vary | X11 first, Wayland as a separate acceptance matrix |
| CI headless smoke is not a real desktop | Xvfb cannot prove compositor/portal behavior | Require manual Mint Cinnamon/Xfce validation |
| Browser memory dominates total session | App-only RAM can mislead | Report app-only and browser/tree RSS separately |
| Full UI redesign may drop existing controls | Feature regression risk | Page inventory + screenshot/flow checks + regression checklist |
| GitHub action versions can change | Outdated workflows can fail or introduce risk | Full-SHA pinning + Dependabot review |

---

## 15 — Reference links

### Linux Mint

- [Linux Mint supported versions and package bases](https://linuxmint.com/download_all.php)
- [Linux Mint 27 “Adrien” release announcement](https://blog.linuxmint.com/?p=5131)
- [Linux Mint 22.3 “Zena” release announcement](https://blog.linuxmint.com/?p=4981)
- [Linux Mint editions and downloads](https://linuxmint.com/download.php)

### Rust / UI / packaging

- [GitHub Actions: Building and testing Rust](https://docs.github.com/en/actions/tutorials/build-and-test-code/rust)
- [eframe documentation](https://docs.rs/eframe/latest/eframe/)
- [eframe feature list](https://docs.rs/crate/eframe/latest/features)
- [rfd documentation](https://docs.rs/rfd/latest/rfd/)
- [cargo-deb documentation](https://github.com/kornelski/cargo-deb)

### GitHub Actions

- [actions/checkout releases](https://github.com/actions/checkout/releases)
- [actions/cache documentation](https://github.com/actions/cache)
- [actions/upload-artifact releases](https://github.com/actions/upload-artifact/releases)
- [Dependabot for GitHub Actions and Cargo](https://docs.github.com/en/code-security/dependabot/dependabot-version-updates)

---

## 16 — Audit limitation and current status

This plan is based on static inspection of the supplied `genio-remake-main.zip`, including its Cargo manifests, Windows-only CI, application startup, platform-specific call sites, egui repaint/shutdown flow and popup renderer. No Rust compilation, automated test, live browser capture, visual runtime test or RAM benchmark has been performed as part of this document update.

The companion GitHub Actions files are **starter templates**, not a claim that the current source already builds on Linux. They become gating workflows only after the platform port and the required `--ci-smoke` harness are implemented. Current performance budgets are targets that still require measurement on the ThinkPad X250-class machine.
