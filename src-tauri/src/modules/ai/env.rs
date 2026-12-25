//! Variables that Ollama and Hugging Face read when they start. They live in the environment of the person's account, and
//! each change keeps the original value to be undone.

use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::{Change, Entry};
use crate::core::{cmdline, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

const USER: &str = "Environment";
const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
pub const MODULE: &str = "ai_env";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Choice,
    Folder,
}

struct Var {
    name: &'static str,
    kind: Kind,
    /// What the program does without the variable.
    default: &'static str,
    options: &'static [&'static str],
    about: Key,
}

impl Var {
    /// Is this the change that alkaline made to it?
    fn is_in(&self, e: &Entry) -> bool {
        matches!(&e.change, Change::Registry { name, .. } if name == self.name)
    }
}

const fn choice(name: &'static str, default: &'static str, options: &'static [&'static str], about: Key) -> Var {
    Var { name, kind: Kind::Choice, default, options, about }
}

/// Values accepted by the documentation of Ollama (docs.ollama.com/faq) and of Hugging Face.
static VARS: [Var; 7] = [
    Var {
        name: "OLLAMA_MODELS",
        kind: Kind::Folder,
        default: r"%USERPROFILE%\.ollama\models",
        options: &[],
        about: Key::ai_env_models,
    },
    choice("OLLAMA_FLASH_ATTENTION", "auto", &["1", "0"], Key::ai_env_flash),
    choice("OLLAMA_KV_CACHE_TYPE", "f16", &["f16", "q8_0", "q4_0"], Key::ai_env_cache),
    choice("OLLAMA_KEEP_ALIVE", "5m", &["0", "5m", "30m", "2h", "24h", "-1"], Key::ai_env_keep),
    choice("OLLAMA_MAX_LOADED_MODELS", "3", &["1", "2", "3", "4"], Key::ai_env_loaded),
    choice("OLLAMA_CONTEXT_LENGTH", "auto", &["2048", "4096", "8192", "16384", "32768", "65536"], Key::ai_env_context),
    Var {
        name: "HF_HOME",
        kind: Kind::Folder,
        default: r"%USERPROFILE%\.cache\huggingface",
        options: &[],
        about: Key::ai_env_hf,
    },
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub name: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub options: &'static [&'static str],
    pub about: Text,
    /// Value in the person's account.
    pub value: Option<String>,
    /// Value for everyone on this PC. It only counts without one in the account.
    pub machine: Option<String>,
    /// alkaline changed it and can put the original back.
    pub changed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub vars: Vec<Row>,
    /// Ollama only reads the variables when it starts.
    pub running: bool,
}

/// The value that a new program would get.
pub fn value(name: &str) -> Option<String> {
    reg::read_str(Hive::Hkcu, USER, name)
        .or_else(|| reg::read_str(Hive::Hklm, MACHINE, name))
        .filter(|v| !v.trim().is_empty())
        .map(|v| cmdline::expand(&v))
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let active = ctx.rollback.active_of(MODULE);
    let vars = VARS
        .iter()
        .map(|v| Row {
            name: v.name,
            kind: v.kind,
            default: v.default,
            options: v.options,
            about: v.about.into(),
            value: reg::read_str(Hive::Hkcu, USER, v.name),
            machine: reg::read_str(Hive::Hklm, MACHINE, v.name),
            changed: active.iter().any(|e| v.is_in(e)),
        })
        .collect();
    let running = win::processes().iter().any(|p| p.name.to_lowercase().starts_with("ollama"));
    Ok(Status { vars, running })
}

#[derive(Debug, Deserialize)]
pub struct Args {
    pub name: String,
    /// `null` = go back to the original value.
    pub value: Option<String>,
}

/// Is the value one that the program understands?
fn check(v: &Var, value: &str) -> Res<()> {
    let ok = match v.kind {
        Kind::Choice => v.options.contains(&value),
        Kind::Folder => {
            let p = Path::new(value);
            p.is_absolute() && p.is_dir() && !value.contains(['"', ';', '%'])
        }
    };
    if ok {
        Ok(())
    } else {
        Err(ApiError::invalid(msg::ai_env_bad(value, v.name)))
    }
}

pub fn set(ctx: &Arc<Ctx>, a: Args) -> Res<Status> {
    let v = VARS.iter().find(|v| v.name == a.name).ok_or_else(|| ApiError::invalid(msg::ai_env_unknown(&a.name)))?;
    match a.value {
        Some(value) => {
            check(v, &value)?;
            let change = Change::registry(Hive::Hkcu, USER, v.name, Some(RegValue::Sz(value)))?;
            ctx.rollback.apply(MODULE, Text::plain(v.name), change)?;
        }
        None => {
            for e in ctx.rollback.active_of(MODULE).into_iter().filter(|e| v.is_in(e)) {
                ctx.rollback.revert(e.id)?;
            }
        }
    }
    super::hardware::forget();
    status(ctx, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn changes_and_goes_back_to_the_original() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-env")));
        reg::write(Hive::Hkcu, USER, "OLLAMA_KEEP_ALIVE", &RegValue::Sz("10m".into())).unwrap();
        let of = |s: &Status, n: &str| s.vars.iter().find(|v| v.name == n).cloned().unwrap();
        let set = |n: &str, v: Option<&str>| set(&ctx, Args { name: n.into(), value: v.map(str::to_string) });
        let s = set("OLLAMA_KEEP_ALIVE", Some("-1")).unwrap();
        assert_eq!(
            (of(&s, "OLLAMA_KEEP_ALIVE").value.as_deref(), of(&s, "OLLAMA_KEEP_ALIVE").changed),
            (Some("-1"), true)
        );
        // A second change still goes back to what was there before alkaline.
        set("OLLAMA_KEEP_ALIVE", Some("0")).unwrap();
        let s = set("OLLAMA_KEEP_ALIVE", None).unwrap();
        assert_eq!(
            (of(&s, "OLLAMA_KEEP_ALIVE").value.as_deref(), of(&s, "OLLAMA_KEEP_ALIVE").changed),
            (Some("10m"), false)
        );
        // One that didn't exist disappears again.
        set("OLLAMA_KV_CACHE_TYPE", Some("q8_0")).unwrap();
        assert_eq!(value("OLLAMA_KV_CACHE_TYPE").as_deref(), Some("q8_0"));
        let s = set("OLLAMA_KV_CACHE_TYPE", None).unwrap();
        assert_eq!(of(&s, "OLLAMA_KV_CACHE_TYPE").value, None);
    }

    #[test]
    fn only_accepts_known_variables_and_values() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-env-bad")));
        let bad = |n: &str, v: &str| set(&ctx, Args { name: n.into(), value: Some(v.into()) }).is_err();
        assert!(bad("PATH", r"C:\x") && bad("OLLAMA_KV_CACHE_TYPE", "f32") && bad("OLLAMA_MODELS", "models"));
        assert!(bad("OLLAMA_MODELS", r"C:\this folder does not exist") && bad("HF_HOME", r"%TEMP%"));
        let dir = temp_dir("ai-env-folder").to_string_lossy().into_owned();
        assert!(set(&ctx, Args { name: "OLLAMA_MODELS".into(), value: Some(dir.clone()) }).is_ok());
        assert_eq!(value("OLLAMA_MODELS"), Some(dir));
        set(&ctx, Args { name: "OLLAMA_MODELS".into(), value: None }).unwrap();
    }

    /// The window of Windows that changes variables suggests folders written with other variables.
    #[test]
    fn a_folder_written_with_another_variable_is_found() {
        reg::write(Hive::Hkcu, USER, "HF_HOME", &RegValue::ExpandSz(r"%USERPROFILE%\models".into())).unwrap();
        let v = value("HF_HOME").unwrap();
        reg::delete_value(Hive::Hkcu, USER, "HF_HOME").unwrap();
        assert!(v.ends_with(r"\models") && Path::new(&v).is_absolute(), "{v}");
    }

    #[test]
    fn every_default_is_explained() {
        for v in &VARS {
            assert!(v.kind == Kind::Folder || v.default == "auto" || v.options.contains(&v.default), "{}", v.name);
        }
    }
}
