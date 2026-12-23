#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use alkaline_lib::{app, cli};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    match args.first().map(String::as_str) {
        Some("--cli") => std::process::exit(cli::run(args[1..].to_vec())),
        // Processo auxiliar do controle de ventoinhas; ver `modules::fans`.
        Some("--fan-guard") => alkaline_lib::modules::fans::guard_main(args.get(1).map_or("", String::as_str)),
        #[cfg(debug_assertions)]
        Some("--devbridge") => {
            let port = value("--devbridge").and_then(|p| p.parse().ok()).unwrap_or(7099);
            std::process::exit(cli::devbridge(port));
        }
        _ => app::run(app::Launch {
            tab: value("--tab"),
            wait_pid: value("--wait-pid").and_then(|p| p.parse().ok()),
            minimized: args.iter().any(|a| a == "--minimized"),
            browser_args: value("--webview-args"),
        }),
    }
}
