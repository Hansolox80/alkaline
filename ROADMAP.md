# ROADMAP — alkaline

Legend: `[ ]` pending · `[x]` done (real backend, interface and checks).
The number in parentheses is the one in the catalog of 32 features.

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

## Next
- [ ] Validate on AMD hardware, with the PawnIO driver, and with Corsair, Razer and serial devices
- [ ] Digital signature, so that SmartScreen stops warning on the first run
- [ ] Reagent and Volatile channels (see [VERSIONING.md](VERSIONING.md))
