#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use genio_application::{AppController, AppPaths, BootstrapOptions, acquire_single_instance_lock};
use genio_domain::CaptureSource;
use genio_secrets::InMemorySecretStore;
use genio_telemetry::{init_logging, redact_text};
use genio_ui::{CiSmokeConfig, GenioEguiApp};
use uuid::Uuid;

const CI_SMOKE_FIXTURE: &[u8] =
    include_bytes!("../../../tests/fixtures/sanitized/single_question.json");

fn resolve_tokio_worker_threads() -> usize {
    if let Ok(raw) = std::env::var("GENIO_TOKIO_WORKERS")
        && let Ok(parsed) = raw.trim().parse::<usize>()
    {
        return parsed.clamp(1, 8);
    }
    // Low-resource default of 2 worker threads on Linux (benchmarkable via GENIO_TOKIO_WORKERS)
    #[cfg(target_os = "linux")]
    {
        2
    }
    #[cfg(not(target_os = "linux"))]
    {
        4
    }
}

fn print_help() {
    println!(
        "Minato IOE v{}\n\n\
         Usage:\n  minato-ioe [OPTIONS]\n\n\
         Options:\n  \
           --ci-smoke    Run deterministic isolated GUI smoke test and exit\n  \
           -V, --version Print version information\n  \
           -h, --help    Print this help message",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return Ok(());
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("minato-ioe {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let ci_smoke_mode = args.iter().any(|a| a == "--ci-smoke")
        || std::env::var("GENIO_CI_SMOKE").is_ok_and(|v| v == "1");

    std::panic::set_hook(Box::new(|info| {
        let msg = redact_text(&info.to_string());
        eprintln!("Minato IOE panic (redacted): {msg}");
    }));

    let _instance_guard = if ci_smoke_mode {
        None
    } else {
        match acquire_single_instance_lock() {
            Ok(g) => Some(g),
            Err(err) => {
                eprintln!("{err}");
                return Ok(());
            }
        }
    };

    let smoke_temp_root = if ci_smoke_mode {
        Some(std::env::temp_dir().join(format!("genio-ci-smoke-{}", Uuid::new_v4())))
    } else {
        None
    };

    let paths = match &smoke_temp_root {
        Some(temp_root) => AppPaths::from_root(temp_root.clone()),
        None => AppPaths::default_for_current_platform(),
    };
    let _log_guard = init_logging(&paths.logs_dir, false);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(resolve_tokio_worker_threads())
        .enable_all()
        .build()
        .expect("Failed to initialize Tokio runtime");

    let bootstrap_opts = if ci_smoke_mode {
        BootstrapOptions {
            secrets: Some(Arc::new(InMemorySecretStore::new())),
            disable_browser_discovery: true,
        }
    } else {
        BootstrapOptions::default()
    };

    let controller: Arc<AppController> = rt
        .block_on(AppController::bootstrap_with_options(paths, bootstrap_opts))
        .expect("Failed to bootstrap Minato IOE");

    if ci_smoke_mode {
        let preview = controller.preview_import_json(CaptureSource::JsonImport, CI_SMOKE_FIXTURE);
        if let Some(report) = preview.report {
            let _ = rt.block_on(controller.confirm_import_report(report));
        }
    }

    let handle = rt.handle().clone();

    let icon = Arc::new(egui::IconData {
        rgba: include_bytes!("../../../assets/icons/icon_32x32.rgba").to_vec(),
        width: 32,
        height: 32,
    });

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Minato IOE")
            .with_app_id("minato-ioe")
            .with_icon(icon)
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };

    let smoke_completed = Arc::new(AtomicBool::new(false));
    let smoke_cfg = if ci_smoke_mode {
        Some(CiSmokeConfig {
            target_frames: 6,
            completed: smoke_completed.clone(),
        })
    } else {
        None
    };

    let run_result = eframe::run_native(
        "Minato IOE",
        native_options,
        Box::new(move |cc| {
            genio_ui::theme::configure_fonts(&cc.egui_ctx);
            Ok(Box::new(GenioEguiApp::with_ci_smoke(
                controller, handle, smoke_cfg,
            )))
        }),
    );

    if let Some(temp_root) = smoke_temp_root {
        let _ = std::fs::remove_dir_all(&temp_root);
    }

    if ci_smoke_mode && !smoke_completed.load(Ordering::SeqCst) {
        eprintln!("Minato IOE CI smoke test exited before rendering target frames.");
        std::process::exit(1);
    }

    run_result
}
