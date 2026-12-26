//! One `llama-server` opened and closed by alkaline: the managed server, and the temporary ones of the benchmarks and of
//! the arena. It answers only this PC, runs without Administrator rights and never outlives the app.

use super::settings::Options;
use super::{accel, calc, gguf::Role, hardware};
use crate::core::child::Child;
use crate::core::llm::{self, Cache, Fit, Model, Setup};
use crate::core::runtime::{self, Backend, Build};
use crate::core::{fmt, ip, local, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Lines of the output that are kept.
const LINES: usize = 600;
/// A 40 GB model on a slow hard drive takes several minutes.
const LOADING: Duration = Duration::from_secs(20 * 60);
/// Reading the file at once opens the model in about half the time, but Windows can't let go of that memory when another
/// program needs it: only when the part in the RAM takes up to half of what is free.
const SPARE: f64 = 0.5;

/// Everything decided about how to open the model.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    pub model: PathBuf,
    pub name: String,
    pub port: u16,
    pub context: u32,
    /// Layers on the card, out of `layers`. Zero with the CPU build.
    pub gpu_layers: u32,
    pub layers: u32,
    pub cpu_moe: u32,
    pub threads: u32,
    pub batch_threads: u32,
    pub cache: Cache,
    pub flash: bool,
    pub backend: Backend,
    pub label: &'static str,
    pub tag: String,
    #[serde(skip)]
    pub exe: PathBuf,
    /// Reads the file at once, instead of bringing each page when it's used.
    #[serde(skip)]
    pub at_once: bool,
    /// What the person had chosen, and whether the quiet mode was on.
    #[serde(skip)]
    pub asked: (Options, bool),
}

/// The build that alkaline would use: the one asked for, the best for this PC or the one there is.
pub fn build(ctx: &Ctx, wanted: Option<Backend>) -> Res<Build> {
    let all = runtime::builds(&ctx.paths);
    let of = |b: Backend| all.iter().find(|x| x.backend == b).cloned();
    if let Some(b) = wanted {
        return of(b).ok_or_else(|| missing(msg::ai_no_build(b.label())));
    }
    of(accel::build()).or_else(|| Backend::ALL.into_iter().find_map(of)).ok_or_else(|| missing(msg::ai_no_runtime()))
}

/// The interface shows the button that installs llama.cpp for this code.
fn missing(message: Text) -> ApiError {
    ApiError { code: "needs_runtime", message }
}

/// The same as [`resolve`], to open the model right away. The card is read again: another model may have just left it.
pub fn prepare(ctx: &Arc<Ctx>, o: &Options) -> Res<Launch> {
    ctx.hub.fresh();
    resolve(ctx, o)
}

/// Fills in what the person left to alkaline, with the memory that is free at this moment.
pub fn resolve(ctx: &Arc<Ctx>, o: &Options) -> Res<Launch> {
    outline(ctx, o, build(ctx, o.backend).map(Some))
}

/// The same numbers for whoever only copies them, even without llama.cpp on this PC: then there's no tag nor folder.
pub fn draft(ctx: &Arc<Ctx>, o: &Options) -> Res<Launch> {
    outline(ctx, o, Ok(build(ctx, o.backend).ok()))
}

fn outline(ctx: &Arc<Ctx>, o: &Options, build: Res<Option<Build>>) -> Res<Launch> {
    let path = o.model.clone().ok_or_else(|| ApiError::invalid(msg::ai_no_model()))?;
    let info = calc::file_info(&path)?;
    let name = super::models::name_of(&path);
    if info.role != Role::Text {
        return Err(ApiError::invalid(msg::ai_cannot_talk(name)));
    }
    let build = build?;
    let backend = build.as_ref().map_or_else(|| o.backend.unwrap_or_else(accel::build), |b| b.backend);
    let h = hardware::read(ctx);
    let mut l = decide(&info.model, info.bytes as f64, o, backend, &h)?;
    l.asked.1 = super::mode::is_quiet(ctx);
    if o.threads.is_none() && l.asked.1 {
        (l.threads, l.batch_threads) = ((l.threads / 2).max(1), (l.batch_threads / 2).max(1));
    }
    (l.name, l.model) = (name, path);
    if let Some(b) = build {
        (l.tag, l.exe) = (b.tag.clone(), b.exe(runtime::SERVER));
    }
    Ok(l)
}

fn decide(m: &Model, bytes: f64, o: &Options, backend: Backend, h: &hardware::Hardware) -> Res<Launch> {
    let context = if m.context > 0 { o.context.min(m.context) } else { o.context };
    // Without Flash Attention, llama.cpp doesn't accept the conversation in a smaller format.
    let cache = if o.flash { o.cache } else { Cache::F16 };
    let s = Setup { context, cache, flash: o.flash, ..Setup::default() };
    let gpu = h.room_now.filter(|_| backend != Backend::Cpu);
    let plan = llm::plan(m, bytes, &s, gpu, h.ram_room_now());
    if plan.fit == Fit::No && o.gpu_layers.is_none() {
        let gb = |b: f64| fmt::num(b / llm::GB, 1);
        let free = gpu.map_or(0.0, |g| g.bytes) + h.ram_room_now().bytes;
        return Err(ApiError { code: "needs_memory", message: msg::ai_no_memory(gb(plan.ram as f64), gb(free)) });
    }
    let layers = m.layers + 1;
    let (threads, batch) = (h.cpu.best.max(1), h.cpu.batch.max(1));
    let gpu_layers = if backend == Backend::Cpu { 0 } else { o.gpu_layers.unwrap_or(plan.on_gpu).min(layers) };
    // The two automatic numbers belong together.
    let cpu_moe = o.cpu_moe.unwrap_or(if o.gpu_layers.is_none() { plan.cpu_moe } else { 0 }).min(m.layers);
    let ram = h.ram_room_now();
    let in_ram = llm::divide(m, bytes, &s, gpu_layers, cpu_moe, gpu, ram).ram as f64;
    Ok(Launch {
        model: PathBuf::new(),
        name: String::new(),
        port: o.port,
        context,
        gpu_layers,
        layers,
        cpu_moe,
        threads: o.threads.unwrap_or(threads),
        batch_threads: o.threads.unwrap_or(0).max(batch),
        cache,
        flash: o.flash,
        backend,
        label: backend.label(),
        tag: String::new(),
        exe: PathBuf::new(),
        at_once: in_ram <= ram.bytes * SPARE,
        asked: (o.clone(), false),
    })
}

impl Launch {
    /// The choices changed after it opened. The numbers above can't tell: the engine adjusts them to the model.
    pub fn is_stale(&self, now: &Options, quiet: bool) -> bool {
        self.asked.0 != *now || (now.threads.is_none() && self.asked.1 != quiet)
    }

    /// They go in variables because a build that doesn't know an option refuses to start.
    pub fn vars(&self) -> Vec<(&'static str, &'static str)> {
        self.at_once.then_some(("LLAMA_ARG_LOAD_MODE", "none")).into_iter().collect()
    }

    /// The options of llama-server, in the order of its own documentation.
    pub fn args(&self) -> Vec<String> {
        let on = |b: bool| if b { "on" } else { "off" };
        let mut a: Vec<String> = vec![];
        let mut add = |k: &str, v: String| a.extend([k.to_string(), v]);
        add("-m", self.model.to_string_lossy().into_owned());
        // A comma would divide the name into two.
        add("--alias", self.name.replace(',', " "));
        add("--host", "127.0.0.1".into());
        add("--port", self.port.to_string());
        add("-c", self.context.to_string());
        add("-np", "1".into());
        add("-ngl", self.gpu_layers.to_string());
        if self.cpu_moe > 0 {
            add("-ncmoe", self.cpu_moe.to_string());
        }
        add("-t", self.threads.to_string());
        add("-tb", self.batch_threads.to_string());
        add("-fa", on(self.flash).into());
        add("-ctk", self.cache.flag().into());
        add("-ctv", self.cache.flag().into());
        // The numbers were already chosen. Without this, the program would change them on its own.
        add("-fit", "off".into());
        // Old conversations kept in RAM: up to 8 GB by default.
        add("-cram", "0".into());
        // Pages open in the browser can't read the answers.
        add("--cors-origins", "localhost".into());
        a.extend(["--metrics", "--no-ui", "--offline"].map(String::from));
        a
    }
}

/// The last lines that the program printed, numbered.
#[derive(Default)]
struct Log {
    lines: VecDeque<String>,
    /// Number of the line after the last one.
    next: u64,
}

impl Log {
    fn push(&mut self, line: String) {
        self.next += 1;
        self.lines.push_back(line);
        if self.lines.len() > LINES {
            self.lines.pop_front();
        }
    }

    fn since(&self, after: u64) -> (u64, Vec<String>) {
        let first = self.next - self.lines.len() as u64;
        (self.next, self.lines.iter().skip(after.saturating_sub(first) as usize).cloned().collect())
    }
}

pub struct Engine {
    pub launch: Launch,
    child: Child,
    log: Arc<Mutex<Log>>,
}

impl Engine {
    pub fn start(launch: Launch) -> Res<Self> {
        if ip::is_listening(launch.port) {
            return Err(ApiError::new(msg::ai_port_busy(launch.port)));
        }
        let log = Arc::new(Mutex::new(Log::default()));
        let to = log.clone();
        let child = Child::start(&launch.exe, &launch.args(), &launch.vars(), move |line| to.lock().push(line))?;
        Ok(Self { launch, child, log })
    }

    /// The person's model is ready to answer. `false` = canceled.
    pub fn wait_ready(&self, cancelled: &dyn Fn() -> bool) -> Res<bool> {
        let began = Instant::now();
        while began.elapsed() < LOADING {
            if cancelled() {
                return Ok(false);
            }
            if self.child.wait(Duration::from_millis(100)) {
                // Lets the last lines arrive.
                std::thread::sleep(Duration::from_millis(200));
                return Err(ApiError::new(self.failure()));
            }
            // It only opens the port after choosing the devices.
            if ip::is_listening(self.launch.port)
                && local::get(self.launch.port, "/health", Duration::from_secs(2)).is_ok_and(|(s, _)| s == 200)
            {
                return Ok(true);
            }
        }
        Err(ApiError::new(msg::ai_load_timeout()))
    }

    pub fn pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn is_running(&self) -> bool {
        self.child.is_running()
    }

    pub fn stop(&self) {
        self.child.stop();
    }

    /// Lines from number `after` on, and the number to ask for next time.
    pub fn log(&self, after: u64) -> (u64, Vec<String>) {
        self.log.lock().since(after)
    }

    /// Why it closed, in the words of the person.
    pub fn failure(&self) -> Text {
        let (_, lines) = self.log(0);
        explain(&lines, self.child.exit_code().unwrap_or(0))
    }
}

/// Known failures, by what llama.cpp prints and by the codes of Windows.
fn explain(lines: &[String], code: u32) -> Text {
    let has = |words: &[&str]| lines.iter().any(|l| words.iter().any(|w| l.contains(w)));
    match code {
        // STATUS_DLL_NOT_FOUND and STATUS_ENTRYPOINT_NOT_FOUND
        0xC000_0135 | 0xC000_0139 => return msg::ai_fail_dll(),
        // STATUS_ILLEGAL_INSTRUCTION
        0xC000_001D => return msg::ai_fail_cpu(),
        _ => {}
    }
    if has(&["unknown model architecture"]) {
        msg::ai_fail_arch()
    } else if has(&["out of memory", "OutOfDeviceMemory", "failed to allocate", "unable to allocate"]) {
        msg::ai_fail_memory()
    } else if has(&["not within the file bounds", "invalid magic", "failed to read"]) {
        msg::ai_fail_file()
    } else if has(&["couldn't bind"]) {
        msg::ai_fail_port()
    } else {
        // Lines look like "0.00.002.924 E srv  load_model: failed to …".
        let last = lines.iter().rev().find(|l| l.contains(" E ") || l.contains("error"));
        let last = last.map(|l| l.split_once(" E ").map_or(l.as_str(), |(_, r)| r).trim().to_string());
        msg::ai_fail_other(last.unwrap_or_else(|| format!("0x{code:X}")))
    }
}

/// A port that nobody uses, for the temporary servers.
pub fn free_port() -> Res<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

#[cfg(test)]
pub mod sample {
    use super::*;

    pub fn launch() -> Launch {
        Launch {
            model: r"D:\My models\It's Olá.gguf".into(),
            name: "Olá Model 8B (Q4_K_M)".into(),
            port: 9931,
            context: 8192,
            gpu_layers: 28,
            layers: 33,
            cpu_moe: 0,
            threads: 8,
            batch_threads: 16,
            cache: Cache::Q8,
            flash: true,
            backend: Backend::Cuda13,
            label: "CUDA 13",
            tag: "b1".into(),
            exe: r"C:\x\llama-server.exe".into(),
            at_once: true,
            asked: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::hardware::sample;
    use super::*;

    fn model(gb: f64) -> (Model, f64) {
        (Model { context: 32768, ..llm::typical(8.0) }, gb * llm::GB)
    }

    #[test]
    fn chooses_what_the_person_left_open() {
        let h = sample::laptop();
        let (m, bytes) = model(4.9);
        let auto = Options { context: 1 << 20, cache: Cache::Q8, ..Default::default() };
        let l = decide(&m, bytes, &auto, Backend::Cuda13, &h).unwrap();
        // Never more than the model was trained for.
        assert_eq!((l.context, l.layers, l.cache), (32768, 33, Cache::Q8));
        assert!(l.gpu_layers > 0 && l.threads == h.cpu.best);
        let mine =
            Options { gpu_layers: Some(99), threads: Some(3), flash: false, cache: Cache::Q8, ..Default::default() };
        let l = decide(&m, bytes, &mine, Backend::Cuda13, &h).unwrap();
        assert_eq!((l.gpu_layers, l.threads, l.cache), (33, 3, Cache::F16));
        assert_eq!(decide(&m, bytes, &mine, Backend::Cpu, &h).unwrap().gpu_layers, 0);
    }

    /// Reading the file at once takes half the time of bringing each page when it's used.
    #[test]
    fn the_file_is_read_at_once_while_there_is_memory_to_spare() {
        const AT_ONCE: [(&str, &str); 1] = [("LLAMA_ARG_LOAD_MODE", "none")];
        let mut h = sample::laptop();
        let vars = |h: &hardware::Hardware, gb, layers, backend| {
            let (m, bytes) = model(gb);
            let o = Options { gpu_layers: Some(layers), ..Default::default() };
            decide(&m, bytes, &o, backend, h).unwrap().vars()
        };
        assert_eq!(vars(&h, 4.9, 99, Backend::Cuda13), AT_ONCE);
        // A third of the model stays in the RAM, and there's twice that free.
        assert_eq!(vars(&h, 4.9, 20, Backend::Cuda13), AT_ONCE);
        assert_eq!(vars(&h, 1.5, 0, Backend::Cpu), AT_ONCE);
        // With little to spare, Windows has to be able to let go of the file when another program needs the memory.
        assert_eq!(vars(&h, 4.9, 0, Backend::Cpu), []);
        h.ram.free = 4.0 * llm::GB;
        assert_eq!(vars(&h, 4.9, 20, Backend::Cuda13), []);
        assert_eq!(vars(&h, 4.9, 99, Backend::Cuda13), AT_ONCE);
    }

    #[test]
    fn only_another_choice_asks_to_open_again() {
        // The engine adjusts all of these numbers to the model and to the build, and the choice is still the same.
        let o =
            Options { context: 1 << 20, gpu_layers: Some(99), cache: Cache::Q8, flash: false, ..Default::default() };
        let (m, bytes) = model(4.9);
        let mut l = decide(&m, bytes, &o, Backend::Cpu, &sample::laptop()).unwrap();
        assert!(!l.is_stale(&o, false));
        assert!(l.is_stale(&Options { context: 4096, ..o.clone() }, false));
        assert!(l.is_stale(&Options { backend: Some(Backend::Vulkan), ..o.clone() }, false));
        // The quiet mode only changes the threads that alkaline chooses.
        assert!(l.is_stale(&o, true));
        l.asked.0.threads = Some(4);
        assert!(!l.is_stale(&Options { threads: Some(4), ..o }, true));
    }

    #[test]
    fn says_when_the_memory_is_not_enough() {
        let h = sample::laptop();
        let (m, bytes) = model(400.0);
        let e = decide(&m, bytes, &Options::default(), Backend::Cuda13, &h).unwrap_err();
        assert_eq!(e.code, "needs_memory");
        // The person can insist.
        assert!(decide(&m, bytes, &Options { gpu_layers: Some(1), ..Default::default() }, Backend::Cuda13, &h).is_ok());
    }

    #[test]
    fn the_server_only_answers_this_pc_and_keeps_the_choices() {
        let h = sample::laptop();
        let (m, bytes) = model(4.9);
        let o =
            Options { gpu_layers: Some(12), cpu_moe: Some(4), context: 4096, cache: Cache::Q4, ..Default::default() };
        let mut l = decide(&m, bytes, &o, Backend::Vulkan, &h).unwrap();
        (l.model, l.name) = (r"C:\Models\Olá.gguf".into(), "A, B".into());
        let a = l.args().join(" ");
        for part in [
            r"-m C:\Models\Olá.gguf",
            "--alias A  B",
            "--host 127.0.0.1",
            "-c 4096",
            "-ngl 12",
            "-ncmoe 4",
            "-ctk q4_0",
            "-fa on",
            "--cors-origins localhost",
        ] {
            assert!(a.contains(part), "{part} isn't in {a}");
        }
    }

    #[test]
    fn explains_the_known_failures() {
        let of = |line: &str, code: u32| explain(&[line.into()], code).to_string();
        assert_eq!(of("x E llama: unknown model architecture: 'new'", 1), msg::ai_fail_arch().to_string());
        assert_eq!(of("ggml_vulkan: ErrorOutOfDeviceMemory", 1), msg::ai_fail_memory().to_string());
        assert_eq!(of("llama_model_load: unable to allocate CUDA0 buffer", 1), msg::ai_fail_memory().to_string());
        assert_eq!(
            of("tensor 'x' data is not within the file bounds, model is corrupted", 1),
            msg::ai_fail_file().to_string()
        );
        assert_eq!(of("", 0xC000_0135), msg::ai_fail_dll().to_string());
        assert!(of("0.00.1 E srv  something new happened", 1).contains("something new happened"));
        assert!(of("nothing useful", 0xBEEF).contains("0xBEEF"));
    }

    #[test]
    fn the_log_gives_only_what_is_new() {
        let mut log = Log::default();
        assert_eq!(log.since(0), (0, vec![]));
        (0..LINES + 5).for_each(|i| log.push(i.to_string()));
        let end = LINES as u64 + 5;
        let (next, all) = log.since(0);
        assert_eq!((next, all.len(), all[0].as_str()), (end, LINES, "5"));
        assert_eq!(log.since(end - 1).1, [(end - 1).to_string()]);
        assert!(log.since(end).1.is_empty() && log.since(end + 50).1.is_empty());
    }
}
