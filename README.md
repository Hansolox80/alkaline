<div align="center">

<img src="src-tauri/icons/icon.png" width="96" alt="">

# alkaline

**Diagnostics, performance and control for your Windows PC, in one small app.**

[![Latest release](https://img.shields.io/github/v/release/Hansolox80/alkaline?label=release&color=4a5058)](https://github.com/Hansolox80/alkaline/releases/latest)
[![Checks](https://github.com/Hansolox80/alkaline/actions/workflows/ci.yml/badge.svg)](https://github.com/Hansolox80/alkaline/actions/workflows/ci.yml)
![Windows 10 and 11, 64-bit](https://img.shields.io/badge/Windows-10%20%7C%2011%20(64--bit)-4a5058)
![English and Portuguese (Brazil)](https://img.shields.io/badge/languages-en%20%7C%20pt--BR-4a5058)
[![MIT license](https://img.shields.io/badge/license-MIT-4a5058)](LICENSE)

[Download](#download) · [Features](#features) · [Principles](#principles) · [Status](#project-status) · [Build](#build-from-source) · [Contributing](CONTRIBUTING.md) · [Docs](#documentation)

<img src="docs/overview.png" width="100%" alt="The Overview, in dark mode: temperatures over time, the Health Audit, cards for the CPU, graphics card, RAM and storage, what is using the RAM and the cost of the power">

<sub>The pictures show version 1.1 with the readings of an example PC.</sub>

</div>

alkaline reads your hardware, explains what it finds in plain words and lets you act on it: temperatures, throttling,
blue screens, latency, benchmarks, fans, drivers, Windows tweaks and AI models that run on your own PC. One window instead of
ten utilities.

## Download

Get the files from the [latest release](https://github.com/Hansolox80/alkaline/releases/latest).

| Package | File | How to use | How to remove |
|---|---|---|---|
| **Installer** | `alkaline-X.Y.Z-setup.exe` | One click, no Administrator needed. Opens the app at the end. | **Settings > Apps** |
| **Portable** | `alkaline-X.Y.Z-portable-win64.zip` | Extract the folder and open `alkaline.exe`. Its data stays in the same folder. | Undo your changes in **Restore**, then delete the folder |

On first run, a short setup asks for your language, theme and preferences. You can skip it.

> [!NOTE]
> alkaline has no digital signature yet, so Windows may show **Windows protected your PC**. Click **More info**, then
> **Run anyway**.

To check that a file is the original one, compare its hash with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\alkaline-*-setup.exe
```

## Features

| Area | What you get |
|---|---|
| **Overview** | Live dashboard with a health audit, a checklist for new PCs, and the Black Box: the last 15 minutes before a crash |
| **Hardware & Sensors** | Full specs, PCIe and USB link speeds, every sensor, drive health, power cost, throttling reasons, blue screens explained, driver latency, reports in HTML, JSON or image |
| **Games & Bottleneck** | FPS estimate, bottleneck detector, overlay without injection, a profile for each game, game library with save folders |
| **Performance & Stress** | CPU and GPU stress with thermal cutoff, RAM test, six benchmarks, before-and-after snapshots, GPU limit, fan curves, Eco Mode, BIOS Guide |
| **Network & Peripherals** | Where the lag comes from, bufferbloat, bandwidth by program, ping, devices on your network, tests for monitor, mouse, keyboard, controller and audio |
| **Tools & Optimization** | 28 reversible Windows settings with quick profiles, cleaner, disk map, startup programs, drivers, phantom USB and COM devices, RGB, dashboard on your phone |
| **Local AI** | Which models your PC can run and how fast, an offline chat and real benchmarks with the engine you already have (Ollama, LM Studio and others), a GGUF inspector, a one-click llama.cpp server, and guides |

Press `Ctrl + K` to jump to any of them. [ROADMAP.md](ROADMAP.md) lists every feature.

<div align="center">
<img src="docs/setup.png" width="80%" alt="The first-run Setup Wizard, in light mode">
</div>

### Standard Mode and Full Mode

alkaline works without Administrator. Windows only gives some readings and controls to an Administrator, and **Full
Mode** unlocks them by restarting the app elevated:

- FPS meter and latency by driver
- Motherboard sensors and fans
- GPU limit
- Memory dumps

To open in Full Mode every time, turn on **Always start as Administrator** in **Settings > Permissions & Startup**.

### Local AI

The seventh area is for language models that run on your own PC, with nothing sent to the internet:

- **Before you download**: a score for your hardware, the models that fit on the card, in the RAM or nowhere, and calculators for
  video memory, layers and formats.
- **What you already have**: every model of Ollama, LM Studio, Hugging Face and others, what each file really is, and the copies
  that only take up space.
- **Your AI programs**: alkaline recognizes 20 of them, such as Ollama, LM Studio, ComfyUI, Jan, Open WebUI, KoboldCpp, TextGen,
  InvokeAI, SwarmUI and Stability Matrix. It shows what each one has open and, when the program allows it, frees its memory in one click.
- **Running**: chat, arena and benchmarks use the engine that you already have: Ollama, LM Studio, KoboldCpp, Jan, GPT4All, vLLM or any
  address compatible with OpenAI. If you have none, alkaline installs the official [llama.cpp](https://github.com/ggml-org/llama.cpp) for
  your card in one click, chooses the settings and opens a server that any program can use.
- **Measuring**: tokens per second, time to the first word, tokens per watt, long conversations and sustained load.

<img src="docs/local-ai.png" width="100%" alt="The Readiness screen of Local AI: a score for the PC and the estimated speed of popular models">

### Optional components

Some features need a driver or a program from somebody else. **Settings > Components & Drivers** installs them one by one or all at
once, from the official pages, and checks each file before running it: PawnIO, WebView2, llama.cpp, OpenRGB, the Visual C++
runtime and Vulkan.

## Principles

- **Honest numbers.** Every reading comes from the hardware. When one isn't available, the app says so and says why. It
  never fills the gap with a guess, and an estimate is always labeled as an estimate.
- **Everything can be undone.** The original value goes to disk before any change to Windows. One click on **Restore**
  puts it back.
- **Offline by default.** No account, no data collection, no ads. The internet is used only when you click on something
  that needs it.
- **Light.** In the tray the window is destroyed, not hidden: 3 to 4 MB of RAM and about 0.02% of the CPU
  on the laptop we test with (Core i7-11800H).
- **No Admin required.** Everything that Windows allows works right away. Full Mode is one click away and optional.

## Architecture

```text
React 19 + TypeScript          interface, drawn in WebView2 (already part of Windows)
        │  one typed IPC command
Rust (Tauri v2)                sensors, tests, tweaks, overlay and mini-widget as native windows
        ├─ NVML · NVAPI · ADL · D3DKMT · PDH · WMI · ETW · SMBIOS · SetupAPI
        ├─ alkaline-sensors    optional process with LibreHardwareMonitor, for the motherboard
        └─ llama-server        optional process of llama.cpp, for the local models
```

There is no chart library, no UI kit and no background service. [CLAUDE.md](CLAUDE.md) has the full architecture, the
conventions and the Windows pitfalls we found along the way.

## Project status

Version 1.0 is stable. Version 1.1 is in beta. Both have been tested on one laptop, with an Intel Core i7-11800H and an NVIDIA
RTX 3060. These paths **have not been tested on real hardware yet**:

- AMD graphics cards
- RGB through Corsair iCUE and Razer Chroma
- External display on a serial port
- The PawnIO driver (temperature of each CPU core and RAM timings)
- New in 1.1, everything that needs Administrator: the drivers of the components, and the settings of the power plan, hibernation, memory
  compression, TRIM, standby memory and DNS servers. They were tested in Wine, where a real driver isn't there to answer
- New in 1.1: the AI chat shared with other devices on the network, and the engines other than Ollama and llama.cpp

If you have one of these, a [bug report](https://github.com/Hansolox80/alkaline/issues/new/choose) or a note saying that
it works is very welcome.

## Build from source

**Requirements**

- Windows 10 or 11
- Node.js 20 or newer
- Rust
- Visual Studio Build Tools (C++)
- .NET 8 SDK, optional, to include the deep sensors component

```powershell
npm ci
npx tauri dev    # run in development
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Check    # test and package
```

## Documentation

| Document | Contents |
|---|---|
| [CLAUDE.md](CLAUDE.md) | Architecture, conventions and Windows pitfalls |
| [VERSIONING.md](VERSIONING.md) | Version numbers, channels and codenames |
| [ROADMAP.md](ROADMAP.md) | Every feature, version by version |
| [PROGRESS.md](PROGRESS.md) | What was built, checked on real hardware and fixed |

## Contributing

Bug reports, hardware reports and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). To report a
security problem, follow [SECURITY.md](SECURITY.md) instead of opening an issue.

## License

[MIT](LICENSE). The licenses of third-party components ship in the package, in `LICENSES.txt`.
