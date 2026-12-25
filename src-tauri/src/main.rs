#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use alkaline_lib::core::host;
use alkaline_lib::modules::components;
use alkaline_lib::{app, cli, uninstall, webview2};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    match args.first().map(String::as_str) {
        Some("--cli") => std::process::exit(cli::run(args[1..].to_vec())),
        // Helper process of the fan control; see `modules::fans`.
        Some("--fan-guard") => alkaline_lib::modules::fans::guard_main(args.get(1).map_or("", String::as_str)),
        // Copy opened as Administrator to install components; see `modules::components`.
        Some(components::ELEVATED) => std::process::exit(components::elevated_main(&args[1..])),
        // Used by the installer: closes the open version, and gives back what the app changed before it leaves the PC.
        Some("--quit") => std::process::exit(!host::quit_running(Duration::from_secs(20)) as i32),
        Some("--webview2") => std::process::exit(!webview2::prepare(args.iter().any(|a| a == "--quiet")) as i32),
        Some("--uninstall") => std::process::exit(uninstall::run(&args[1..])),
        Some("--version") => std::process::exit(cli::version()),
        #[cfg(debug_assertions)]
        Some("--devbridge") => {
            let port = value("--devbridge").and_then(|p| p.parse().ok()).unwrap_or(7099);
            std::process::exit(cli::devbridge(port));
        }
        // With "always as Administrator" on, `run` hands over to an elevated copy before any window or WebView2 exists.
        _ => app::run(app::Launch {
            tab: value("--tab"),
            wait_pid: value("--wait-pid").and_then(|p| p.parse().ok()),
            minimized: args.iter().any(|a| a == "--minimized"),
            setup: value("--setup-step").and_then(|s| s.parse().ok()),
            setup_from: value("--setup-from").map(Into::into),
            browser_args: value("--webview-args"),
            args,
        }),
    }
}
