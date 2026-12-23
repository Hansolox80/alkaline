//! Modos sem janela: linha de comando para diagnóstico e testes, e ponte HTTP de desenvolvimento.

use crate::core::paths::Paths;
use crate::core::{errlog, host, ApiError, Ctx, Res};
use crate::{modules, routes};
use serde::Deserialize;
use serde_json::Value;
use std::io::BufRead;
use std::sync::Arc;
use std::time::Duration;

const HELP: &str = "\
Uso:
  alkaline.exe --cli list                        lista os comandos
  alkaline.exe --cli <comando> [json] [--warm s] executa um comando e mostra o JSON
  alkaline.exe --cli @passos.json                executa uma sequência no mesmo processo
  alkaline.exe --cli -                           lê um passo por linha da entrada e responde um JSON por linha

Passos: [{\"cmd\": \"app.live\", \"args\": {}, \"wait\": 1000}, ...]; `wait` é a pausa em ms antes do comando.
`--warm s` espera a telemetria coletar por s segundos antes de executar (padrão: 0 em um comando, 2 em passos).
No PowerShell, termine com `| Out-Host`: sem isso ele não espera a resposta.";

#[derive(Deserialize)]
struct Step {
    cmd: String,
    #[serde(default)]
    args: Value,
    #[serde(default)]
    wait: u64,
}

/// Contexto completo, sem janela, usando a pasta de dados normal do usuário.
fn context() -> Arc<Ctx> {
    let paths = Paths::discover();
    errlog::install(&paths.root);
    host::start();
    let ctx = Ctx::new(paths);
    ctx.start_telemetry();
    modules::start_background(&ctx);
    ctx
}

fn finish(ctx: &Arc<Ctx>) {
    modules::shutdown(ctx);
    ctx.hub.shutdown();
    ctx.hub.sidecar.lock().stop();
}

pub fn run(mut args: Vec<String>) -> i32 {
    attach_console();
    let mut warm = None;
    if let Some(i) = args.iter().position(|a| a == "--warm") {
        warm = args.get(i + 1).and_then(|s| s.parse::<f64>().ok());
        args.drain(i..(i + 2).min(args.len()));
    }
    let Some(cmd) = args.first().cloned() else {
        println!("{HELP}");
        return 2;
    };
    if cmd == "list" {
        routes::COMMANDS.iter().for_each(|c| println!("{c}"));
        return 0;
    }
    if cmd == "-" {
        return piped();
    }
    let steps = match cmd.strip_prefix('@') {
        Some(file) => match std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|t| {
            serde_json::from_str::<Vec<Step>>(t.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
        }) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Não foi possível ler {file}: {e}");
                return 2;
            }
        },
        None => {
            let json = args.get(1).map(String::as_str).unwrap_or("null");
            let Ok(a) = serde_json::from_str(json) else {
                eprintln!("Argumentos não são JSON válido: {json}");
                return 2;
            };
            vec![Step { cmd, args: a, wait: 0 }]
        }
    };
    let ctx = context();
    let multi = steps.len() > 1;
    std::thread::sleep(Duration::from_secs_f64(warm.unwrap_or(if multi { 2.0 } else { 0.0 }).clamp(0.0, 600.0)));
    let mut code = 0;
    for s in steps {
        std::thread::sleep(Duration::from_millis(s.wait));
        let t = std::time::Instant::now();
        let r = routes::dispatch(&ctx, &s.cmd, s.args);
        if multi {
            println!("### {} ({} ms)", s.cmd, t.elapsed().as_millis());
        }
        match r {
            Ok(j) => println!("{j}"),
            Err(e) => {
                println!("{}", serde_json::json!({ "error": e }));
                code = 1;
            }
        }
    }
    finish(&ctx);
    code
}

/// Conversa com quem abriu o processo, por entrada e saída padrão. Termina quando a entrada fecha.
/// É como os roteiros testam o modo completo sem abrir uma porta que outro programa possa usar.
fn piped() -> i32 {
    let ctx = context();
    for step in std::io::stdin().lock().split(b'\n').map_while(Result::ok).filter_map(|l| parse(&l)) {
        let r = step.and_then(|s| {
            std::thread::sleep(Duration::from_millis(s.wait));
            routes::dispatch(&ctx, &s.cmd, s.args)
        });
        println!("{}", r.unwrap_or_else(|e| serde_json::json!({ "error": e }).to_string()));
    }
    finish(&ctx);
    0
}

/// Passo de uma linha da entrada; `None` se ela está vazia. O PowerShell pode pôr uma marca invisível (BOM) na primeira.
fn parse(line: &[u8]) -> Option<Res<Step>> {
    let line = line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line).trim_ascii();
    (!line.is_empty()).then(|| serde_json::from_slice(line).map_err(|e| ApiError::invalid(e.to_string())))
}

/// O executável de versão final não tem console; aproveita o do terminal que o chamou.
/// Ao anexar, o Windows troca a entrada e a saída pelas do console, então o que já ia para um arquivo ou para outro
/// programa é devolvido ao lugar.
fn attach_console() {
    use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE};
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE,
    };
    unsafe {
        let redirected = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| {
            let h = GetStdHandle(id).ok().filter(|h| [FILE_TYPE_DISK, FILE_TYPE_PIPE].contains(&GetFileType(*h)));
            (id, h)
        });
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        for (id, h) in redirected {
            if let Some(h) = h {
                let _ = SetStdHandle(id, h);
            }
        }
    }
}

/// Serve o mesmo `dispatch` por HTTP em 127.0.0.1, para abrir a interface em um navegador comum.
#[cfg(debug_assertions)]
pub fn devbridge(port: u16) -> i32 {
    use crate::core::httpd::{serve, Reply, Response};
    let ctx = context();
    let l = match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Porta {port}: {e}");
            return 1;
        }
    };
    println!("ponte de desenvolvimento em http://127.0.0.1:{port}");
    let c = ctx.clone();
    host::on_event(move |e| {
        if e == host::Event::Quit {
            finish(&c);
            std::process::exit(0);
        }
    });
    serve(l, Arc::default(), 32 << 20, move |r, _| {
        let cors = |mut x: Response| {
            x.headers.push(("Access-Control-Allow-Origin", "*".into()));
            x.headers.push(("Access-Control-Allow-Headers", "content-type".into()));
            Reply::Http(x)
        };
        if let ("GET", Some(source)) = (r.method.as_str(), r.path.strip_prefix("/frame/")) {
            return cors(Response::new(200, "application/octet-stream", routes::image(&ctx, source)));
        }
        if r.method != "POST" {
            return cors(Response::text(204, ""));
        }
        let Ok(s) = serde_json::from_slice::<Step>(&r.body) else {
            return cors(Response::text(400, "json inválido"));
        };
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| routes::dispatch(&ctx, &s.cmd, s.args)));
        cors(match out {
            Ok(Ok(j)) => Response::json(j),
            Ok(Err(e)) => Response { status: 400, ..Response::json(serde_json::to_string(&e).unwrap_or_default()) },
            Err(_) => Response::text(500, "pânico no comando"),
        })
    });
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linhas_da_entrada() {
        let cmd = |l: &[u8]| parse(l).map(|r| r.map(|s| s.cmd).map_err(|e| e.code));
        assert_eq!(cmd(b"{\"cmd\":\"app.info\"}\r"), Some(Ok("app.info".into())));
        assert_eq!(cmd(b"\xEF\xBB\xBF{\"cmd\":\"app.info\"}"), Some(Ok("app.info".into())));
        assert_eq!((cmd(b""), cmd(b" \r"), cmd(b"\xEF\xBB\xBF\r")), (None, None, None));
        // Acento fora do UTF-8 vira um erro na resposta, não o fim da conversa.
        assert_eq!(cmd(b"{\"cmd\":\"\xE1\"}"), Some(Err("invalid")));
    }
}
