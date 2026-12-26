//! Commands ready to copy, with the numbers that alkaline would use on this PC.

use super::engine::{self, Launch};
use super::models::{self, Source};
use super::settings::{self, Options, Sampling};
use crate::core::llm::Cache;
use crate::core::{Ctx, Res};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Args {
    /// `None` = the saved ones.
    pub options: Option<Options>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Commands {
    pub launch: Launch,
    /// For PowerShell, which is what the Windows Terminal opens.
    pub server: String,
    pub cli: String,
    pub modelfile: String,
    /// Creates the model in Ollama from the Modelfile and opens it.
    pub ollama: String,
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Commands> {
    let s = settings::read(ctx);
    let o = a.options.unwrap_or(s.server);
    let l = engine::draft(ctx, &o)?;
    let program = |name: &str| program(&l, name);
    // A model that Ollama already has keeps its name there.
    let tag = models::find(&l.model).filter(|i| i.source == Source::Ollama).and_then(|i| i.tags.into_iter().next());
    let name = tag.clone().map_or_else(|| short(&l.name), |t| format!("{}-alkaline", t.replace([':', '/'], "-")));
    let from = tag.unwrap_or_else(|| format!("\"{}\"", l.model.display()));
    Ok(Commands {
        server: format!("{} {}", program("llama-server.exe"), server(&l)),
        cli: format!("{} {}", program("llama-cli.exe"), common(&l)),
        modelfile: modelfile(&from, &l, &s.sampling),
        ollama: ollama(&name, &l),
        launch: l,
    })
}

/// Without llama.cpp installed by alkaline, the name alone runs the one that the person has.
fn program(l: &Launch, name: &str) -> String {
    match l.exe.parent().filter(|f| !f.as_os_str().is_empty()) {
        Some(folder) => format!("& {}", quote(&folder.join(name).to_string_lossy())),
        None => name.to_string(),
    }
}

/// Single quotes: PowerShell doesn't change anything inside them.
fn quote(s: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || r"\/:._-".contains(c);
    if !s.is_empty() && s.chars().all(plain) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}

fn common(l: &Launch) -> String {
    let on = if l.flash { "on" } else { "off" };
    let mut s = format!("-m {} -c {} -ngl {}", quote(&l.model.to_string_lossy()), l.context, l.gpu_layers);
    if l.cpu_moe > 0 {
        let _ = write!(s, " -ncmoe {}", l.cpu_moe);
    }
    let _ =
        write!(s, " -t {} -tb {} -fa {on} -ctk {} -ctv {}", l.threads, l.batch_threads, l.cache.flag(), l.cache.flag());
    s
}

fn server(l: &Launch) -> String {
    format!("{} --host 127.0.0.1 --port {}", common(l), l.port)
}

fn modelfile(from: &str, l: &Launch, s: &Sampling) -> String {
    let mut f = format!("FROM {from}\n");
    let mut set = |k: &str, v: String| {
        let _ = writeln!(f, "PARAMETER {k} {v}");
    };
    set("num_ctx", l.context.to_string());
    set("num_gpu", l.gpu_layers.to_string());
    set("num_thread", l.threads.to_string());
    set("temperature", s.temperature.to_string());
    set("top_p", s.top_p.to_string());
    set("top_k", s.top_k.to_string());
    set("min_p", s.min_p.to_string());
    set("repeat_penalty", s.repeat_penalty.to_string());
    if let Some(seed) = s.seed {
        set("seed", seed.to_string());
    }
    if !s.system.trim().is_empty() {
        // Three quotes in the middle would end the text.
        let _ = writeln!(f, "SYSTEM \"\"\"{}\"\"\"", s.system.trim().replace("\"\"\"", "\"\""));
    }
    f
}

fn ollama(name: &str, l: &Launch) -> String {
    // Flash Attention and the format of the conversation belong to the whole program, not to one model.
    let cache = if l.flash { l.cache } else { Cache::F16 };
    format!(
        "$env:OLLAMA_FLASH_ATTENTION = '{}'\n$env:OLLAMA_KV_CACHE_TYPE = '{}'\nollama create {name} -f .\\Modelfile\nollama run {name}",
        u8::from(l.flash),
        cache.flag()
    )
}

/// A name that Ollama accepts: lowercase letters, numbers, dots and dashes.
fn short(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'a'..='z' | '0'..='9' | '.' => c,
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' => 'o',
            'ù'..='ü' => 'u',
            _ => '-',
        };
        if c != '-' || !(out.is_empty() || out.ends_with('-')) {
            out.push(c);
        }
    }
    let out = out.trim_matches(['-', '.']);
    if out.is_empty() {
        "local-model".into()
    } else {
        out.chars().take(60).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::engine::sample::launch;
    use super::*;

    #[test]
    fn the_commands_survive_spaces_and_quotes() {
        let l = launch();
        assert_eq!(
            server(&l),
            r"-m 'D:\My models\It''s Olá.gguf' -c 8192 -ngl 28 -t 8 -tb 16 -fa on -ctk q8_0 -ctv q8_0 --host 127.0.0.1 --port 9931"
        );
        assert_eq!(quote(r"C:\x\llama-server.exe"), r"C:\x\llama-server.exe");
        assert!(common(&Launch { cpu_moe: 5, ..l }).contains("-ncmoe 5"));
    }

    #[test]
    fn whoever_only_uses_ollama_also_gets_the_commands() {
        let mine = Launch { exe: r"C:\My tools\b9000\llama-server.exe".into(), ..launch() };
        assert_eq!(program(&mine, "llama-cli.exe"), r"& 'C:\My tools\b9000\llama-cli.exe'");
        assert_eq!(program(&Launch { exe: Default::default(), ..launch() }, "llama-cli.exe"), "llama-cli.exe");
    }

    #[test]
    fn writes_a_modelfile_that_ollama_accepts() {
        let s = Sampling { system: "Say \"hi\".\n\"\"\"end".into(), seed: Some(3), ..Default::default() };
        let f = modelfile("llama3.2:3b", &launch(), &s);
        assert!(
            f.starts_with("FROM llama3.2:3b\nPARAMETER num_ctx 8192\nPARAMETER num_gpu 28\nPARAMETER num_thread 8\n"),
            "{f}"
        );
        assert!(f.contains("PARAMETER seed 3\n") && f.ends_with("SYSTEM \"\"\"Say \"hi\".\n\"\"end\"\"\"\n"), "{f}");
        assert_eq!(short("Olá Português 8B (Q4_K_M)"), "ola-portugues-8b-q4-k-m");
        assert_eq!(short("你好"), "local-model");
        let o = ollama("m", &launch());
        assert!(o.contains("OLLAMA_KV_CACHE_TYPE = 'q8_0'") && o.ends_with("ollama run m"), "{o}");
        assert!(ollama("m", &Launch { flash: false, ..launch() }).contains("= 'f16'"));
    }
}
