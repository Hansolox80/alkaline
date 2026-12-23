# alkaline

**Diagnostics, performance and control for your Windows PC, in one small app.**

alkaline reads your hardware, explains what it finds in plain words and lets you act on it: temperatures, throttling,
blue screens, latency, benchmarks, fans, drivers, Windows tweaks. One window instead of ten utilities, in English and
Portuguese (Brazil).

![FPS estimate for each game with a given CPU and graphics card](docs/fps.png)

## What it does

| Area | What you get |
|------|--------------|
| **Overview** | Live dashboard with a health audit, a checklist for new PCs, and the Black Box: the last 15 minutes before a crash |
| **Hardware & Sensors** | Full specs, PCIe and USB link speeds, every sensor, drive health, power cost, throttling reasons, blue screens explained, driver latency, reports in HTML, JSON or image |
| **Games & Bottleneck** | FPS estimate, bottleneck detector, overlay without injection, a profile for each game, game library with save folders |
| **Performance & Stress** | CPU and GPU stress with thermal cutoff, RAM test, six benchmarks, before-and-after snapshots, GPU limit, fan curves, Eco Mode, BIOS Guide |
| **Network & Peripherals** | Where the lag comes from, bufferbloat, bandwidth by program, ping, devices on your network, tests for monitor, mouse, keyboard, controller and audio |
| **Tools & Optimization** | Reversible Windows tweaks, cleaner, disk map, startup programs, drivers, phantom USB and COM devices, RGB, dashboard on your phone |

Press `Ctrl + K` to jump to any of them. The complete list of the 32 features is in [ROADMAP.md](ROADMAP.md).

<p>
  <img src="docs/bios.png" width="49%" alt="The BIOS Guide, in dark mode">
  <img src="docs/setup.png" width="49%" alt="The Setup Wizard, in light mode">
</p>

## Zero bloat, on purpose

- **Honest numbers.** Every reading comes from the hardware. When one isn't available, the app says so and says why. It
  never fills the gap with a guess, and an estimate is always labeled as an estimate.
- **Everything can be undone.** The original value goes to disk before any change to Windows. One click on **Restore**
  puts it back.
- **Offline by default.** No account, no data collection, no ads. The internet is used only when you click on something
  that needs it.
- **Light.** In the tray the window is destroyed, not hidden: about 6 MB of RAM and 0.05% of the CPU on the
  laptop we test with (Core i7-11800H).
- **No Admin required.** Everything that Windows allows works right away. Full Mode is one click away and optional.

## Install

Get both files from the [latest release](https://github.com/Hansolox80/alkaline/releases/latest). They run on 64-bit
Windows 10 and 11.

| | How to use | To remove |
|---|---|---|
| **Installer** `alkaline-X.Y.Z-setup.exe` | One click, without Admin. Opens the app at the end. | Settings > Apps |
| **Portable** `alkaline-X.Y.Z-portable-win64.zip` | Extract the folder and open `alkaline.exe`. | Undo your changes in **Restore**, then delete the folder |

The first time, a short setup asks for your language, theme and preferences. You can skip it.

alkaline has no digital signature yet, so Windows may show "Windows protected your PC". Click **More info** and then
**Run anyway**. To make sure that the file is the original one, compare it with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\alkaline-1.0.0-setup.exe
```

### Standard Mode and Full Mode

Some readings are only given by Windows to an Administrator: FPS meter, latency by driver, motherboard sensors, fans, GPU
limit and memory dumps. **Full Mode** restarts the app elevated and unlocks them. The rest works the same without it.

## How it is built

```text
React 19 + TypeScript          interface, drawn in WebView2 (already part of Windows)
        │  one typed IPC command
Rust (Tauri v2)                sensors, tests, tweaks, overlay and mini-widget as native windows
        ├─ NVML · NVAPI · ADL · PDH · WMI · ETW · SMBIOS · SetupAPI
        └─ alkaline-sensors    optional process with LibreHardwareMonitor, for the motherboard
```

There is no chart library, no UI kit and no background service. [CLAUDE.md](CLAUDE.md) has the full architecture, the
conventions and the Windows pitfalls we found along the way.

## Build it yourself

You need Node 20 or newer, Rust and, on Windows, the Visual Studio Build Tools (C++). With the .NET 8 SDK, the deep
sensors component also goes into the package.

```powershell
npm ci
npx tauri dev
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Check   # checks, portable, installer and checksums
```

## More

- [VERSIONING.md](VERSIONING.md): version numbers, channels and the alkali metals behind the names
- [ROADMAP.md](ROADMAP.md): the 32 features
- [PROGRESS.md](PROGRESS.md): what was built, checked on real hardware and fixed

[MIT](LICENSE) license. The licenses of third-party components go in the package, in `LICENSES.txt`.
