# ROADMAP — alkaline

Legend: `[ ]` pending · `[x]` done (real backend, interface and checks).
The number in parentheses is the one in the catalog of 32 features of 1.0. The Local AI pillar of 1.1 has a list of its own.

## Stage 1 — Foundation, identity and base telemetry
- [x] Tauri v2 project, typed IPC contract, `--cli` mode
- [x] Dark and light design system, own title bar, sidebar with the 6 pillars, telemetry footer
- [x] Command palette (Ctrl + K), tray with the window destroyed, single instance
- [x] One-click elevation that keeps the open tab
- [x] Providers: Windows (PDH/NT), NVML/NVAPI, ADL, D3DKMT, manufacturer WMI, sidecar
- [x] (1) Overview and health audit
- [x] (4) Full system information and PCIe/USB inspector
- [x] (5) Real-time sensors
- [x] (6) Graphics card
- [x] (8) Drive health
- [x] (9) Power and cost
- [x] (13) HTML/JSON/PNG export and anonymous mode

## Stage 2 — Deep diagnostics, Black Box, network and peripherals
- [x] (3) 15-minute Black Box with crash detection
- [x] (7) Throttling
- [x] (10) Blue screen and crash translator
- [x] (11) DPC latency
- [x] (12) Who is using my hardware
- [x] (24) Network: lag source, bufferbloat, bandwidth by program, ping, LAN
- [x] (25) Peripherals: monitor, mouse, keyboard, controller, audio

## Stage 3 — Stress, benchmarks and snapshots
- [x] (19) CPU/GPU stress with thermal cutoff
- [x] (20) RAM test and WHEA watcher
- [x] (21) Six benchmarks with history
- [x] (22) Snapshots and comparison

## Stage 4 — Games, overlay and automation
- [x] (14) FPS estimate
- [x] (15) Bottleneck detector
- [x] (16) Overlay
- [x] (17) Automatic profiles
- [x] (18) Games and saves

## Stage 5 — Reversible maintenance and thermal control
- [x] Rollback engine and restore points
- [x] (26) Windows optimizer
- [x] (2) New PC assistant
- [x] (27) Disk map and shader cleaner
- [x] (28) Phantom USB and COM devices
- [x] (29) Startup programs and scheduled tasks
- [x] (23) Power limit, fan curves, Eco Mode, stability, BIOS Guide

## Stage 6 — Ecosystem, audit and packaging
- [x] (30) Driver center
- [x] (31) RGB through OpenRGB, iCUE and Chroma
- [x] (32) Remote dashboard, serial display, mini-widget
- [x] Performance, memory and bug audit
- [x] `scripts/build-release.ps1`: portable and NSIS installer

## International release
- [x] Repository in English
- [x] Interface, reports, overlay, tray, installer and remote dashboard in English and Portuguese (Brazil)
- [x] First-run Setup Wizard
- [x] `VERSIONING.md`, codenames and channels, with a single source for the version

## 1.1 — Sodium

Everything below is in `1.1.0-beta.1`, a beta (Reagent channel).

### Everyday use
- [x] Settings in the sidebar, with four screens: general, components, permissions and startup, about
- [x] Portable copy that keeps its data beside it, with a first run of its own
- [x] RAM card on the Overview: in use, available, modules, channels, slots, timings
- [x] What is using the RAM, program by program: on the Overview and in Hardware & Sensors > Memory
- [x] The whole Overview in the default window, with cards that keep their size
- [x] "Always start as Administrator", next to "Open with Windows"
- [x] Components & Drivers: seven optional components, one by one or all at once, with a single permission request
- [x] A receipt of what was installed, so that no component asks for the same update twice
- [x] Setup Wizard in six steps, with the components
- [x] Dashboard on the phone with the look of the app: RAM, storage, power, the game in focus and the local AI server

### Optimization
- [x] 28 reversible settings in six groups: graphics, processor, memory and storage, network, input and audio, privacy
- [x] Standby memory, TRIM, DNS servers, power saving of the network cards, Windows timer, memory integrity and optional services
- [x] Four quick profiles that show every value before changing anything
- [x] Restore with the value before and after of each change

### Local AI pillar
**Readiness & Calculators**
- [x] (1) AI readiness score, axis by axis
- [x] (2) What runs on this PC, model by model
- [x] (3) Video memory and KV cache calculator
- [x] (4) Formats (quantization) side by side
- [x] (5) Layers that fit on the card right now
- [x] (6) Several cards and `--tensor-split`
- [x] (7) Upgrade simulator
- [x] (8) Time to open a model

**Programs**
- [x] (9) CUDA, Vulkan, DirectML, OpenCL, ROCm, NPU and CPU instructions
- [x] The active engine, chosen once for the whole pillar: Ollama, LM Studio, llama.cpp, KoboldCpp, Jan, GPT4All, vLLM or another address
- [x] (10) AI programs installed and open: 20 of them, what each one is doing and a button to free its memory
- [x] (11) Local model server, with live logs
- [x] (12) One-click llama.cpp
- [x] (13) CUDA, Vulkan or CPU, with the fastest one measured here
- [x] (14) Variables of Ollama and Hugging Face, through the rollback engine
- [x] (15) Programs that hold video memory

**Models & GGUF Inspector**
- [x] (16) Every model on the drives, wherever each program keeps it
- [x] (17) GGUF inspector that doesn't load the model
- [x] (18) Structure check and SHA-256
- [x] (19) Repeated models and leftovers of downloads
- [x] (20) Space by program
- [x] (21) Move a model to another drive, checked before the original goes away
- [x] (22) Catalog of recommended models, compared with this PC

**Benchmarks & Efficiency**
- [x] (23) Speed of the video memory, the RAM and the PCIe bus
- [x] (24) Reading a prompt (pp512, pp2048)
- [x] (25) Writing (tg128, tg512), time to first token and between tokens
- [x] (26) Longer and longer conversations
- [x] (27) Tokens per watt and cost of a million tokens
- [x] (28) Sustained load, with temperature and throttling
- [x] (29) History and comparison of two runs

**Playground & Offline Diagnosis**
- [x] (30) Chat with the active engine, or with a server of another PC
- [x] (31) Report of this PC for a local model to explain, shown and editable before it goes
- [x] (32) Arena: one question, two models
- [x] (33) Sampling controls and system prompts
- [x] (34) Commands and Modelfile for this PC
- [x] (35) Token counter
- [x] (36) Conversations and arenas in Markdown or JSON

**Optimization & Protection**
- [x] (37) Dedicate the PC to AI
- [x] (38) Quiet AI
- [x] (39) Threads for this processor
- [x] (40) Warning when a model spills to the RAM
- [x] (41) Heat limit for the server
- [x] (42) AI servers exposed to the network
- [x] (43) Drivers recent enough

**Local API, Network & Savings**
- [x] (44) Servers on this PC and what they have loaded
- [x] (45) Live server: requests, conversation memory, tokens
- [x] (46) Chat on the phone through the local network, off by default
- [x] (47) Local against cloud
- [x] (48) AI profile in the report, and a card in PNG

**Guides, Images & Audio**
- [x] (49) Glossary with the numbers of this PC
- [x] (50) Which model to choose, in three clicks
- [x] (51) Troubleshooting that checks this PC
- [x] (52) Images (Flux, SDXL) and speech to text (Whisper)

### Under the hood
- [x] Bug hunt in the whole project (list in [PROGRESS.md](PROGRESS.md))
- [x] Every number, formula and state checked against its source, with a test for each correction
- [x] Visual audit that measures every screen against 49 rules, on six example PCs, in five window sizes, both themes and both languages
- [x] A walk around every screen with the real mouse and the real keyboard
- [x] Live data sent by the backend, only with what changed
- [x] Less memory and processor, open and in the tray (table in [PROGRESS.md](PROGRESS.md))

## Next
- [ ] `1.1.0` in the Base channel, after the beta has been used on more PCs
- [ ] Validate on AMD hardware, with the PawnIO driver, and with Corsair, Razer and serial devices
- [ ] Digital signature, so that SmartScreen stops warning on the first run
- [ ] Reagent and Volatile channels (see [VERSIONING.md](VERSIONING.md))
