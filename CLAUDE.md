# alkaline — architecture guide and conventions

Diagnostics, performance, control and optimization suite for Windows 10/11.
The name is always `alkaline`, lowercase, including window titles, installer and texts.

## Non-negotiable principles

1. **Honest data.** No value is made up, simulated or silently approximated. Every reading uses `SensorValue`
   (`Available | RequiresAdmin | Unsupported | Unavailable(reason)`) and the UI shows the state. Estimates are labeled as estimates.
2. **Everything that changes Windows goes through `core::rollback`.** The record goes to disk *before* the change.
3. **Offline by default.** The internet is used only after an explicit action of the person (bufferbloat, drivers, HowManyFPS,
   components). The conversations with a local model never leave the PC.
4. **Without Admin the app opens and works.** Elevated features show the "Unlock Full Mode" banner.
5. **English in the repository, two languages in the app.** Code, comments, scripts, documents and commits are in English.
   Every text a person sees comes from the dictionaries, in `en` and `pt-BR`. Short sentences, acronyms explained in tooltips
   (`src/lib/glossary.ts`).
6. **Tests never touch the person's Windows.** No test changes real settings, startup entries, Game Bar or Registry.

## Structure

```
src-tauri/src/
  main.rs            entry point: --cli, --version, --devbridge (debug), --quit, --webview2 and --uninstall (installer), or the app.
                     With "always start as Administrator" it asks Windows before the window exists, once per run
  uninstall.rs       what is undone in Windows before the app is removed
  webview2.rs        installs the official WebView2 when it is missing (some Windows 10 PCs)
  app.rs             window, tray, Tauri life cycle
  routes.rs          single table of IPC commands ("module.action" -> typed handler)
  i18n/              languages of the backend: en.rs, pt_br.rs and the `msg::` functions generated from them
  core/              infrastructure: value, error, ctx, config, branding, paths, rollback, elevation, telemetry,
                     wmi (its own COM thread), etw, reg, http, providers/* (sensor sources),
                     errlog (internal failures, in `errors.log`),
                     worker (long jobs), heavy (one heavy test at a time), load (CPU load),
                     hwwatch (WHEA errors), frames (live image), frametimes (1% low), sys/* (Windows),
                     fps (ETW meter), hud (native panels: overlay and mini-widget), scan (parallel folder scan),
                     wipe (cleaning that spares files in use), store (names of Store apps), autostart,
                     gpuctl (GPU limit in watts or clock), sys/tweaks (the reversible optimizations), folders, fmt,
                     audio (output volume), ip (connections and ports), httpd (local HTTP and WebSocket), serial (COM ports),
                     host (native thread: hotkeys, sleep, light windows), recycle (Recycle Bin without losing a file),
                     download + signature + unzip (files from the internet: resumed, checked, extracted),
                     child (programs opened in the background, never left behind), local (HTTP with this PC and the local network only),
                     ai_programs (the AI programs of this PC: where they are, what is open), secret (a key kept by Windows, DPAPI),
                     runtime (builds of llama.cpp), llm (memory and speed of a model, pure math),
                     lan + web (address, QR code, firewall and the shared look of the pages opened on a phone),
                     heap (counts memory requests, only in tests), pretend (a Windows in memory, only in tests)
  modules/<module>/  one directory per feature; they don't import each other, only `core`
                     (documented exception: aggregating modules `overview`, `export`, `snapshots`, `profiles`, `assistant`,
                     `ai` and `remote`)
  modules/components/  optional components and drivers: catalog, detection, versions, receipts, install queue and its elevated copy
  modules/ai/        the Local AI pillar: hardware score, calculators, GGUF reader, models, benchmarks, chat, sharing.
                     `runtime` is the active engine (which one, its models, its state), `talk` speaks the language of each one
src/
  components/ui/     design system (Card, Button, Toggle, Tabs, Choices, SensorText, LineChart...)
  layout/            TitleBar, Sidebar, CommandPalette, AdminBanner
  setup/             first-run Setup Wizard, loaded only when it is needed
  modules/<module>/  screens; they mirror the backend modules
  modules/ai/        the eight Local AI screens. Pure logic lives in files without React, which is what the tests load
  i18n/              en.ts, pt-BR.ts and the `useI18n()` hook; `ai/` has the texts of the Local AI pillar, loaded with it
  lib/               ipc (transport), telemetry (store), patch (what changed), window (visible, focused), format, units, measure,
                     compare, glossary
  lab/               windows of their own: monitor tests and the 3D scenes (WebGL2) of the stress test and the benchmark
  types/ipc.ts       contract mirrored from Rust; `cargo test contract` checks that the commands match
src-tauri/installer/alkaline.nsi   template of the one-click installer (NSIS), filled in by Tauri
sidecar/alkaline-sensors/   deep sensors (C# net472 + LibreHardwareMonitorLib), JSON over stdin/stdout
sidecar/test/               the same program with a fake board, for `scripts/test-sensors.mjs`
scripts/build-release.ps1   makes the portable, the installer and the checksums in `release/` (`-Check` runs every check first)
scripts/licenses.mjs        gathers the licenses of everything that is distributed
scripts/hw/                 validation scripts for the real PC, used by `drive.mjs`
scripts/visual/             visual audit: opens every screen with the readings of example PCs and measures what is out of place
src-tauri/examples/frames.rs   test program with a known FPS, to check the meter
```

## Languages

- `en` is the reference and the fallback; `pt-BR` has exactly the same keys and the same `{values}`. Tests fail on any
  missing key, extra key or different placeholder, on both sides.
- Interface: `const { t, rich, lang } = useI18n()` inside components, the global `t` from `@/i18n` everywhere else.
  Constant tables hold keys, never translated text, because the language changes without a restart.
- Backend: `msg::some_key(values)` gives a `Text`, which is translated only when it is shown or sent. Files on disk keep the
  key and the values, so old records also change language.
- Plural: `{n|game|games}`. Values travel in °C; only the text changes unit (`src/lib/units.ts`, `core::fmt`).
- The texts of the Local AI pillar (`ai.…`) can only be used under `src/modules/ai/`: they load with it. A test checks.
- Portuguese belongs only in `src/i18n/pt-BR.ts`, `src/i18n/ai/pt-BR.ts`, `src-tauri/src/i18n/pt_br.rs` and the texts of
  `alkaline.nsi`. The other exceptions are functional: names that Windows itself translates, regional driver pages and the name of
  the language.
- The language is saved as `"language"` in `config.json`. On the first run it is the one of Windows.

## Version

`core::branding` formats everything from `CARGO_PKG_VERSION`: display version, codename and channel. Nothing else writes the
version by hand. The three manifests move together and the release script refuses to run when they differ. Rules, channels
and codenames: [VERSIONING.md](VERSIONING.md).

## IPC

- There is **one** Tauri command, `api(cmd, args)`. It runs `routes::dispatch` in `spawn_blocking`; no handler holds the main thread.
- To add a command: write the handler `fn(&Ctx, Args) -> Res<T>` in the module, register it in `routes.rs` and declare it in `src/types/ipc.ts`.
- Long jobs follow the `start` / `status` / `stop` pattern; the UI asks for `status` while the screen is visible (`useJob`).
- **Live data isn't asked for, it arrives.** `app.live {follow}` returns everything once; after that the backend posts to the window
  only what changed in each reading (`News { base, changes, points }`), at the pace that the person chose. When a message is late or
  its `base` doesn't match, the page asks again. In a browser (development) it asks every second.
- A component takes only its slice: `useReading((s) => …)` for a value, `useLive((l) => …)` for the store, `LiveText` for a number
  inside a text. `kept` (`lib/patch.ts`) keeps the old object where nothing changed, so memoized components don't draw again.
  The points of a chart come from `usePoints`, which hands over only what the width of the chart can show.
- `News.alone` says that nobody has touched the PC for a minute and no heavy test is running. The numbers go on at the same pace;
  what is expensive follows `useCalm` (drawing a chart) or `usePace` (asking for the list of programs).
- The running state of each module lives in a `static` of the module itself. Shared state lives in `Ctx`.
- The second command, `frame(source)`, returns an image in bytes (width, height, RGBA): `bench` (benchmarks) or `overlay` (preview).
- A new read command also goes into `scripts/contract-steps.json`, used to check the contract on real hardware.
- The same `dispatch` serves `alkaline.exe --cli <cmd> [json]`, used in tests on real hardware.
  `--cli -` talks over standard input and output, one JSON per line: that is how `scripts/hw/admin.mjs` tests Full Mode without opening a port.

## Setup Wizard

- It opens when `onboarding_completed` is `false` or missing in `config.json`. Settings opens it again.
- The portable copy has a `config.json` of its own, so its first run is always a first run (see "Data folders").
- Every choice is saved the moment it is made, through the same commands that Settings uses. Skipping keeps the defaults.
- "Open with Windows" is off by default and only writes the startup entry, through the rollback engine, if the person turns it on.
- Restarting as Administrator carries the step and the data folder (`--setup-step`, `--setup-from`), and the wizard resumes on step 5 (components).

## Data folders (`core::paths`)

- Installed: everything in `%APPDATA%\alkaline`, and what can be downloaded again in `%LOCALAPPDATA%\alkaline`.
- Portable: the file `portable.txt` next to the executable (only the .zip has it) moves the data to `data\` beside it: `config.json` in
  the folder itself (`paths.settings`) and the histories of each PC in `data\pc-<id>` (`paths.root`).
- What is needed to give Windows back its original state is always in `%APPDATA%` (`paths.undo`): it only makes sense in the Windows
  that was changed, and every copy of alkaline there has to see the same list. A new file goes there if it says what to undo or give back.
- `ALKALINE_DATA_DIR` puts everything in one folder, the files of WebView2 included. Tests and scripts use it.
- Only one copy runs at a time. `app::take_over` asks which one stays when the open one runs from another folder.

## Design tokens (`src/index.css`)

| Token | Dark | Light |
|---|---|---|
| canvas | `#1A1D20` | `#F4F5F7` |
| chrome (title bar/sidebar) | `#1F2327` | `#ECEEF1` |
| card | `#24282D` → `#21252A` | `#FFFFFF` |
| border | `rgba(255,255,255,.08)` | `#E2E5E9` |
| active pill | `#30353B` | `#DDE1E6` |
| text / secondary | `#F3F5F7` / `#98A0A9` | `#181B1F` / `#5B636D` |
| track / fill | `#16191C` / `#8E97A2` | `#E6E9ED` / `#6B7480` |
| healthy / warning / critical | `#A5C0B2` `#7D9A8C` / `#C9B48C` / `#CC8F94` | darker tones of the same hues |

- The look is the one of 1.0: clean, monochrome, little text on the screen. What is secondary stays in a `Fold`, closed.
- The size of a card never follows its values: one line each, with fixed heights.
- Color only with a meaning, and always dull. No neon, no flashy gradients, no colored shadows.
- `tabular-nums` on every number that changes (class `num`).
- Cards: `rounded-xl`, 1px border, `p-5`/`p-6`.
- Controls are 36 px tall (`md`), or 28 px (`sm`) beside small text. What is side by side has the same height and the same middle.
- Cards side by side end together: a grid of cards has no `items-start`, and a column with several of them is a `Column`.
- A button without a background (`bare`) at the edge of a card has its text on the margin of the card: `flush-left`/`flush-right` on
  the button, `flush-end` on the row.
- Numbers side by side go in `Stats`. In a table, a name that can be long is `Td grow`, a second line is `sub` (an empty one keeps the
  height of the row), and advice about a row goes below the table (`Advice`). Every row has the same height.
- The names of the dashed lines of a chart go in its `Legend` (`refs`), never over the curves.
- Text cut for lack of room is `truncate`, and the tooltip shows the rest. An explanation is `data-tip`, never `title`.
- The ring of the focus takes 4 px around a control. A line that is cut and can hold one gives it that room (`-m-1 p-1`) and keeps its
  height: two of them go in a flex column, and one whose words can wrap has a fixed height. A row as wide as its card draws the ring
  inside (`-outline-offset-2`). A dialog uses `useDialog()`, which gives the focus back when it closes, and `lib/focus.ts` gives it back
  to a control that was off while it worked.
- A number never leaves its unit, nor a fact its words, at the end of a line: `format.ts` and `t()` join them with U+00A0, `facts()` joins
  a list with " · ", and `fmt::together` does it in the backend. `plain()` gives back common spaces for searches, copies and files.
- The window has from 1040×680 points up, and less on a small screen with a large scale: 1366×768 at 150% leaves 910×464.
- No continuous animation while the window is idle: every redrawn frame costs CPU. Hidden, everything stops; without the focus,
  the charts draw every 5 s (`lib/window.ts`), because alkaline may be on a second monitor.
- Charts: our own Canvas 2D (`LineChart`). No chart libraries. The canvas has exactly the pixels of its place on the screen, and thin
  lines sit on whole ones (`crisp`): at 125% and 150%, one pixel more or less makes the browser stretch the picture at every frame.

## Conventions

- Rust: `cargo fmt`, `clippy` without warnings. `unsafe` only around FFI, with handles in RAII types (`core::win::Handle`, `RegKey`...).
- API errors: `ApiError { code, message }`; `code = "requires_admin"` makes the UI show the elevation banner.
- Strict TypeScript; no `any`. Timers and listeners are always cleaned up in `useEffect`.
- Units: temperature in °C, power in W, clock in MHz, memory in bytes over IPC (formatting only in the UI).
- Commits: in English, a short sentence in the imperative that says what changes for whoever uses it ("Add the Setup Wizard",
  "Fix the GPU limit on laptops"). The body explains the reason, when it isn't obvious.

## Windows pitfalls already mapped

- **GPU DLLs** (`nvml.dll`, `nvapi64.dll`, `atiadlxx.dll`, `amdadlx64.dll`): only at runtime, through `core::win::system_dll`. Never `#[link]`.
  That function and the `/DEPENDENTLOADFLAG` in `.cargo/config.toml` limit the search to System32: a DLL dropped next to the exe doesn't get in.
- **Optimus**: asking NVML wakes up the dedicated GPU on laptops, and so does loading `nvml.dll`. `core::providers::gpu` checks the
  power state of the device first, for both.
- **Load and memory of a card** come from the graphics kernel (`d3dkmt::Meter`), one call per engine, and not from the performance
  counters, which have hundreds of instances. The voltage of NVIDIA is slow to read: every 5 s (`Slow`), or at every reading for whoever
  asked with `gpu.look` or `sensors.list` in the last seconds.
- **A drive that is asleep** wakes up when somebody asks for its health: `core::sys::storage` checks first, and the screen shows the last
  reading.
- **Files only in the cloud** (OneDrive) download when they are opened: `win::only_in_cloud` before reading a model.
- **The Recycle Bin destroys what doesn't fit** even when it was asked to recycle: only through `core::recycle`, which checks the space first.
- **The clock of Windows goes back** (sync, dual boot): measure time with `Instant`. What is saved with a date starts over.
- **A panic inside a callback of Windows aborts the process**: wrap the body in `core::win::guarded`.
- **PDH** has translated names: always use `PdhAddEnglishCounterW`.
- **WMI/COM**: only through the `core::wmi` thread, with a timeout. Never `CoInitialize` on a Tokio thread.
- **WebView2 is a separate process**: to spend little in the tray, the window is *destroyed*, not hidden.
- **Main window without GPU** (`LEAN_ARGS`): saves about 60 MB. Only the `scene` window (3D) turns the GPU on, with a data
  folder of its own, because different arguments can't share the same folder.
- **WebView2 keeps what it once used**: the window goes to the low level of memory 30 s after another program takes its
  place, or after a minute with nobody at the PC, and back to normal at the first key or movement (`app::Calm`). The program
  gives back what the last screens used 20 s after the person stays on one (`app::Stay`).
- **The browser never lets go of a question about printing**: its own style asks `break-inside` for each `<thead>`, and keeps the
  answer for ever. `index.css` answers it once, for every table.
- **ETW event IDs** need Admin (real-time session). End the session on exit and clean orphan sessions by name on start.
- **Console**: child processes (`powercfg`, `schtasks`) use `CREATE_NO_WINDOW`; the output comes in the OEM code page.
- **SMBIOS** uses 0 and 0xFFFF for "unknown"; size 0x7FFF means an extended field.
- **Sidecar**: lives inside a Job Object with `KILL_ON_JOB_CLOSE`; when it loses stdin it gives the fans back to automatic.
  It sends only codes and data: the texts are written by the app. Orders come before readings: a slow board would leave a fan without them.
  LibreHardwareMonitor waits 10 ms for the bus of the board and then drops the order without telling, so every order, and the closing,
  runs inside `Buses`, which takes the same bus first. The library also ignores the same speed twice: a refused fan goes back to automatic.
- **PawnIO**: without this signed driver, no user program reads MSRs (temperature of each Intel/AMD core). The app says so.
- **FPS**: only with Admin (ETW session `alkaline-fps`). `core::fps::watch` renews the lease; without requests for 4 s the session closes.
- **Hidden High Performance plan**: `power::ensure_scheme` makes a copy with a fixed GUID of alkaline; the rollback deletes it.
- **Optimizations** (`core::sys::tweaks`): the state is always read from Windows, never from `config.json`. What one optimization writes
  goes in one group (`Rollback::apply_many`), so it counts once and comes out whole. The preview shows the lines of the same `Change`
  objects that are applied. A choice that makes no sense on this PC comes `fixed`, with the reason, and is refused.
- **The Restore screen says what happened**: `Shown::add` joins the equal lines that Windows keeps in two places, and one of the settings
  that share a value (`DX_LIST`) appears alone. "Back to the Windows default" is only for what the person really put back.
- **Undoing is exact**: a `Change::Registry` keeps the value byte for byte (`reg::read_exact`) and the first key that it had to make
  (`made`), which goes away with the last value. Every new kind of `Change` needs `line()` (what, before, after) and `holds()`.
- **The settings of a power plan** are read and written only in the plan that Windows says is active. Without an answer, nothing is assumed.
  Of the turbo modes, only "Disabled" changes something on current processors: the "Efficient" choice is a clock limit.
- **Services**: only the ones of `optimizer::services::KNOWN`. `ChangeServiceConfig2W` creates a value even to say "not delayed", so it is
  called only when that changes.
- **Static C runtime** (`+crt-static`): the person doesn't need the VC++ Redistributable.
- **Fans**: the one who writes speeds is `fans::engine`. A sibling process (`--fan-guard <folder>`) gives automatic control back if
  the app crashes. On Alienware the WMI only accepts a boost added to the firmware curve (`control: 'boost'`).
- **Hard links**: `core::scan` counts each file once by its MFT index; without that, Steam games added up twice.
- **Scheduled tasks**: `GetTasks` only returns the hidden ones with `TASK_ENUM_HIDDEN`. Changing a task keeps the whole XML.
- **Store names** come as `ms-resource:`; `core::store` resolves them through the package. Never show the internal name.
- **WebView2 memory**: `App.tsx` asks for a collection 2.5 s after changing screens; out of focus for 30 s, the window moves
  to the low memory level. Only the argument list in `app.rs` counts: with a repeated `--disable-features`, the last one wins.
- **Driver dates** are midnight UTC: format them with `driverDate` (UI) or `utc_date` (Rust), or they land on the previous day.
- **Device IDs** (`DEVPKEY_Device_Parent` and the like) come with different capitalization; compare without case.
- **Driver pages**: Intel and MSI answer 403 to programs. In those cases there is only a link and a notice, never a supposed version.
- **RGB**: a single thread (`rgb::engine`) talks to OpenRGB, iCUE and Chroma. `rgb_original.json` keeps the colors from before and goes away
  once they are given back. `slow` components write to their own memory: no animation on them. The `icue\` library (MIT) goes next to the exe.
- **Remote dashboard**: read-only, by principle; no route may change the PC. The code goes in the QR code after the `#`, and only
  devices on the same subnet get in. The page is `modules/remote/page.html` with `core/web.css` and `core/web.js`, which it shares with
  the chat page of Local AI (`modules/ai/share.html`), and nothing from outside. On a phone it isn't https: no Wake Lock, no clipboard.
- **Components**: `modules::components::elevated` is a copy of alkaline that runs as Administrator with a single prompt. It only accepts
  items of the catalog, by name, and checks each file again after copying it to a folder that only administrators can write.
  A version is only compared after `version::normalize`, and `0.0.0.0` means that the program doesn't say its version. What alkaline
  installs leaves a receipt (`receipt.rs`): with the same tag or package as the latest one, the component is up to date, whatever its
  executable declares.
- **AI engine**: every screen that runs a model asks `ai::runtime` who answers. Never ask for llama.cpp where another engine will do, and
  say in the option itself what only one engine can do. Ollama reports its own times in nanoseconds: `total` and the first word include
  `load_duration`. Its `size_vram` counts any buffer that isn't plain RAM, so on a PC without a graphics card it says nothing about a card.
- **llama-server**: options change between builds. What isn't essential goes by environment variable (`LLAMA_ARG_…`), which an older
  build ignores, instead of an argument, which it refuses. It listens only on 127.0.0.1: a phone goes through `ai::share`, which asks
  for the code of the QR code.
- **Before opening a model** ask for a fresh reading (`hub.fresh()`): the last one may still count the model that has just closed.
- **Video memory speed** is measured with a shader that reads (`bench::vram`), timed by the clock of the card. Copying within the card gives
  less than half of the real number.
- **Windows Firewall**: block beats allow. Whoever cancels the Windows prompt ends up with block rules turned on.
- **Window without focus** (`WS_EX_NOACTIVATE`) doesn't follow the mouse in the standard move loop; `core::hud` drags on its own.
- **Connecting to a closed localhost port** takes more than 1 s on Windows; check first with `core::ip::is_listening`.
- **A stuck reading looks like a good one**: whoever stops a test by temperature compares the `ts` of the telemetry. The same `ts` twice
  is a lost sensor, not a stable temperature.
- **Antivirus and backup hold files** for moments: read and write data only through `core::paths` (`read_json`, `write_atomic`),
  which try again and write one at a time. A restore history that doesn't open blocks any change to Windows.
- **Standard account**: Windows asks for an administrator's password and the elevated app runs under that account, with another `HKCU` and
  another data folder. `elevation::other_account` notices and the interface says so.
- **Access denied** only becomes `requires_admin` if the app isn't elevated yet (`error::denied_code`).
- **Wine forgives what Windows doesn't**: also run `cargo test` on a real Windows. Example: WinHTTP cancels the read when the session or
  the connection closes, so `core::http::Response` holds both until the end.
- **`AttachConsole`** replaces redirected input and output with the console's; `cli.rs` puts the originals back. PowerShell
  may put a BOM at the start of the input and doesn't wait for windowed programs: end the command with `| Out-Host`.
- **One ping at a time** gets sparse exactly when the connection worsens: `network::bloat` sends at a fixed pace, and a lost packet counts
  as the slowest.
- **Tests on the person's PC**: wait for the condition with `core::until`, never for a fixed time, and compare Windows with what was there
  before, not with an assumed value. A test doesn't close the person's programs or move the cursor (`core::hud` has its own for tests).
  In tests, `Hive::Hkcu` is a key only of the process, in memory (`core::reg`): stopping halfway changes no setting.
  Everything else that the optimizations read and write (other hives, power plans, services, hibernation, network cards) comes from
  `core::pretend`, a Windows in memory: `tweaks::factory_windows()` puts there how Windows comes, and holds the lock of those tests.
  `pretend::stop` stands in front of every call that changes Windows, and a test reads the sources to check that none is missing.
  `core::rollback` refuses, in tests, any change that isn't in one of the two: undoing a failed one also writes to Windows.
  In `scripts/hw/`, whatever changes Windows is behind `--allow-changes`, even if undone right after, and takes the person's go-ahead.
- **An expired deadline proves nothing**: a busy PC answers late. The OpenRGB version, for example, comes from the order of the answers:
  it asks for the version and the count, and only an old server answers the second one directly.
- **Real-time ETW delivers in batches**, about once per second: use the time of the event (`Event::qpc`), not of its arrival.
- **VRAM in use**: the first version of NVML's memory reading counts what the driver reserves for itself (about 150 MB). `nvml::memory`
  uses the second one, as `nvidia-smi` does.
- **PCIe on laptops**: the card often gets fewer lanes than the chip supports, by design. The audit and the PCIe screen both say so.
- **Limit in watts on laptops**: NVML reports the range, but since driver 530 NVIDIA refuses the change. `core::gpuctl`
  moves on to the clock limit, and every saved limit carries its unit.
- **Files next to the exe** (`sensors\`, `icue\`): only through `core::paths::beside_exe`. Searching also in the code folder or in the
  current folder, in release, would let any program swap an executable that runs as Admin.
- **Closing the app from outside**: only `alkaline.exe --quit`, which gives back fans, lights and limits. `taskkill` leaves that for the
  next start.
- **Installer**: Tauri's default template removes the old version before installing the new one, which would undo the person's tweaks
  on every update. Ours only replaces the files. It follows the language of Windows (English, unless it is Portuguese). Without a
  digital signature, SmartScreen warns on the first run.

## Checks

```
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
npx tsc --noEmit && npm run build && npm test
```
In the Linux build container add `--target x86_64-pc-windows-msvc` (the tests run in Wine).

Sensors component: `node scripts/test-sensors.mjs` (needs the .NET SDK) runs it with a fake board.

Visual audit, after any change to a screen (needs Chrome and a debug build):
```
alkaline.exe --devbridge 7110
ALKALINE_STANDARD=1 alkaline.exe --devbridge 7112        another copy, without the rights of an Administrator, with its own ALKALINE_DATA_DIR
VITE_BRIDGE=1 npx vite build --outDir <ui>
node scripts/visual/audit.mjs <ui> --bridge 7110+7112
```
It has to end with "nothing out of place". `--only`, `--pc`, `--lang`, `--size` and `--theme` narrow it, `--clicks` also presses everything
(run it at 1040x680 and at 1360x880: the wide window has columns that the narrow one doesn't), `--pc laptop+all` goes through every state
of the AI engine, `--answers <file>` keeps what the example PCs said for `node scripts/check-contract.mjs <file>`, and `--shots` keeps the
pictures. `--size 1360x816@1.25` opens a browser at the scale of a laptop, and the PC `crowded` has long names and hundreds of rows. The
program answers in one language at a time, so two walks in different languages need two bridges. In a debug build the bridge also takes
`pc`, the hardware of an example PC for the sums of local AI.

- `input.mjs`, with the same options, uses every screen with the real mouse and the real keyboard: run it after any change to a dialog, a
  button or a list.
- `calculator.mjs` walks the memory calculator, and `phone.mjs` the pages of the phone.
- `moved.mjs <before> <after>` tells what has another place or size between two builds of the interface. Run it after any change to the
  UI kit or to `src/index.css`: 4 px missing between two lines overlap nothing, so no rule of the audit sees them.
- `leaks.mjs` walks every screen several times and counts nodes, handlers, timers, JavaScript memory and the objects that the browser
  itself keeps.
- `check.mjs` proves that every rule still sees its problem: a new rule starts there.

Leaks: `cargo test --lib -- --ignored --nocapture reads_do_not_leak` repeats every reading and counts handles, threads and
graphics objects; `turning_on_and_off` does the same while turning each feature on and off (it opens network ports). Run one at a time.
Costs: `what_a_reading_costs` and `what_each_question_costs`, also ignored, print the time and the memory requests of each part of a reading.
