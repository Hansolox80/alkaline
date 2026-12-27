# PROGRESS — alkaline journal

## Environment

| | Build container | Validation PC |
|---|---|---|
| System | Ubuntu 24.04 (cross-compilation) | Windows 11 Home SL 26H2, build 26300 |
| Rust | 1.97.0 + `x86_64-pc-windows-msvc` target through `lld-link` | 1.99.1 msvc |
| Node | 22.24 | 22.23 |
| Windows SDK | 10.0.26100 (official NuGet) | 10.0.26100 + Build Tools 2022 |
| .NET SDK | 8.0 (builds the net472 sidecar) | not installed (runtimes only) |
| WebView2 | none (UI tested in Chrome against the real backend in Wine) | 159.0 |
| Hardware | virtual | i7-11800H, RTX 3060 Laptop, Intel UHD, 2×8 GB DDR4-3200, 165 Hz |

Known limits of the environment: no AMD hardware, no PawnIO driver and no RGB controller to validate those paths.

## 1.1.0-beta.1 — Sodium

The first beta of the line. Nothing of 1.1 was published before it. Three internal builds came first, numbered beta.1 to beta.3 at the
time. Everything they had is here, and by decision of the owner the number went back to the first one after the revision below.

### Revision of the whole app

**Settings, and the first run of the portable**
- Settings has a place of its own at the bottom of the sidebar, with four screens: General & Appearance, Components & Drivers, Permissions
  & Startup, About & Diagnostics. The gear left the title bar. A last screen saved by an older build still opens the right place, and a
  test follows every link of the interface and of the backend to a screen that exists.
- The Setup Wizard didn't open in the portable on a PC that already had alkaline: both copies used the settings in `%APPDATA%\alkaline`,
  where the setup was already done. The portable now keeps its settings and histories in a `data` folder beside it (the mark is
  `portable.txt`, documented in the `README.txt` of the package), with a folder for each PC, because the history of one PC says nothing
  about another. What undoes the changes made to Windows stays in the account that was changed.
- With another copy open, for example the installed one in the tray, opening the portable only brought up that one, without a word. Now
  it says which copy is open and asks whether to close it.
- One damaged field in `config.json` lost every other setting and opened the setup again. Now only that field goes back to its default.

**The update that never ended**
- OpenRGB asked to be updated forever. The official 1.1 installer (the file on its site, by SHA-256) leaves an `OpenRGB.exe` that declares
  the version `0.0.0.0`, and that was compared with `1.1.0`. Windows itself lists the program as 1.1.0.
- The same loop had two more ways to happen. For llama.cpp, "the latest" was the newest tag online, even when that tag had no package for
  this PC. And an update that failed installed the version of the catalog again and called it a success.
- Now every version goes through one normalizer (`release_0.9` = `0.9` = `0.9.0`, builds such as `b9950`, and `0.0.0.0` = not told), and
  everything that alkaline installs leaves a receipt in `components_state.json`: the tag, the SHA-256 of the package and of the installed
  file, the folder and the date. The receipt only counts while the file is there with the same hash. A program without a version says so
  and never asks for an update by itself.
- The other components went through the same check. One that waits for a restart says "Restart needed" and isn't offered again.
- llama.cpp is shown as what it is, optional: only for who doesn't use Ollama or LM Studio, or wants direct control of the layers.

**The AI engine that the person already has**
- One active engine for the whole pillar, chosen at the top of Programs, Benchmarks, Playground and Local API: Ollama, LM Studio, the
  llama.cpp server of alkaline, KoboldCpp, Jan, GPT4All, vLLM or any OpenAI-compatible address, with a key when the server asks for one.
  Without a choice, the one that is installed or running is used. Nobody who has one of them is told to install llama.cpp.
- With Ollama everything comes from its own API: the models, what each one takes of the card, and the speed measured with the
  durations that it reports, in nanoseconds. It can be started, tested and told to give the memory back.
- Chat, arena, offline diagnosis, benchmarks, sharing, savings and the guide that solves problems follow the active engine. What only
  llama.cpp can do (forcing layers in the arena of files, the KV cache in Q8) says so in that option, and nowhere else.
- The key of a server is kept encrypted by Windows for this account (DPAPI), and never goes to a report or to the phone.
- Bugs found on the way, each one with a test: the chat could never work with GPT4All (it refuses an unknown field); the list of Jan
  included online services; Ollama's embedding models were offered for a chat; the progress of the short speed test passed 100%; the
  comparison of two runs invented differences; the time to the first word included the opening of the model; Ollama's answers were missing
  from the savings; and on a PC without a graphics card, Ollama reports part of the model "on the card" on processors with AMX, which is
  the memory of the processor.

**Validated**
- Two tests repeat the OpenRGB loop on the old logic, where they fail, and pass now.
- A real Ollama 0.40.26 in the build container, on a processor, with three small models: list, chat, arena, diagnosis, speed and context
  benchmarks, custom address, wrong address, unload. LM Studio, KoboldCpp, Jan, GPT4All and vLLM only against test servers that answer as
  their documentation says.

### Truthfulness & Data Accuracy Audit

Every number, formula, state and explanation was read again, module by module, against its source. What was wrong was corrected, each
one with a test that repeats the mistake. What was right is listed at the end, with the reason.

**Local AI: one formula for every model**
- `Llama 3.1 8B` on "card + RAM" while `Qwen3.5 9B`, a larger one, fits "on the card" is true, not a mistake of the sum, but the screen
  didn't say why. Qwen3.5 keeps a summary of the conversation in 24 of its 32 layers: with 8K of context it takes 0.32 GB, against
  1.07 GB of Llama. Now the weights, the conversation, the working memory and the driver are shown apart, and a larger model of the same
  family can never fit better than a smaller one (test over the whole catalog).
- "In use" smaller than the file was impossible. The calculator used two formulas. Now there is one, `core::llm`, for the calculator, the
  catalog, the readiness, the benchmarks and the export: weights + conversation + working memory + driver, never below the file.
- gpt-oss was published with its experts already in 4 bits (MXFP4), so FP16 and Q8 of it don't exist with the sizes that the table
  invented. The real files go from 62.6 to 65.4 GB in the 120B and from 11.6 to 13.8 GB in the 20B, and those are the ones shown.
- The speed of a mixture of experts comes from the parameters that work on each token (5.1 of the 117 billion of gpt-oss 120B), not from
  the size of the file. Checked for the 14 mixtures of the catalog. The sizes of 40 models are the ones of the official files; the others
  are at most 1.1% away.
- The RAM of 35 GB/s and the points for a drive that nobody measured were invented. Without the speed of the memory there is no estimate
  of tokens per second, and without a measurement the drive says "not measured".
- The bandwidth of the card is the maximum memory clock × 2 × bus ÷ 8. On the RTX 3060 Laptop it gives 336 GB/s and the benchmark measured
  326.7. Each screen, the report and the poster say which one they show: "in theory" or "measured".
- Instructions of the processor come from CPUID and from what Windows saves for them (XGETBV), never from the name of the model.
- Estimates against the real llama.cpp on the test laptop: 3.30 and 5.51 GB expected, 3.08 and 5.44 measured (Qwen3 4B, Gemma 2 9B);
  67 to 108 and 13 to 21 tokens per second expected, 91.0 and 19.6 measured.
- The cost of the answers was the energy after the power supply. The bill is of what leaves the wall: now it counts what the supply
  loses, as the energy card always did.

**FPS estimate**
- Laptop and desktop cards of the same name are different entries, with their own memory and power, and one is never taken for the other
  (RTX 3060 Laptop with 6 GB, RTX 3060 with 12 GB). Seven cards that fell on a neighbor have an entry of their own.
- The confidence of the match is on the screen. A card that isn't in the base says so, with a wider range, instead of an exact number.
- With less video memory than the game asks for, the lower end of the range opens: the drop depends on the scene, and nobody can give one
  number for it.
- References: the GPU and CPU hierarchies of Tom's Hardware ([1](https://www.tomshardware.com/reviews/gpu-hierarchy,4388.html),
  [2](https://www.tomshardware.com/reviews/cpu-hierarchy,4312.html)), the comparisons of laptop cards of Notebookcheck
  ([1](https://www.notebookcheck.net/GeForce-RTX-3060-vs-GeForce-RTX-3060-Laptop-GPU_10960_10478.247598.0.html),
  [2](https://www.notebookcheck.net/GeForce-RTX-4070-4060-4050-Laptop-Analysis-Nvidia-s-new-Mainstream-Laptop-GPUs-in-Review.696414.0.html))
  and the reviews of TechSpot.

**Bottleneck and FPS meter**
- A loading screen, a menu and a frame limiter were accused of "processor at its limit". Loading is now a verdict of its own and stays out
  of the averages, as does the time with the game in the background.
- A core taken by another program was blamed on the game, and a full video memory was a limit even with nothing in the RAM.
- A game running on the integrated graphics had no verdict: it was compared with the other card.

**Sensors**
- Processors with two kinds of cores: the counter of Windows is a percentage of the base clock of each core, and the Registry has the same
  clock for all of them. The fast ones showed 5.85 GHz, and the throttling hint compared with the wrong base. Each kind has its own base now
  ([source](https://github.com/platmon/platmon/pull/115)).
- AMD cards that only report the draw of the chip showed it as the draw of the whole card. It has its own name now.
- DirectX stopped at level 12_1, because Direct3D 11 can't say more. The question goes to Direct3D 12, which knows 12_2 (12 Ultimate).
- The graphics of the first Ryzen laptops counted as a dedicated card, and the Iris Xe MAX, which is one, as integrated.
- Memory: installed, usable by Windows, reserved for the hardware, available and in cache are separate lines, as in the Task Manager.

**Drives**
- The life of SATA SSDs could come from a counter that never moves: 100% forever. "ST" anywhere in the name made it a Seagate, and
  a counter that only some brands have was read in all of them. The meaning of each attribute now depends on the maker
  ([smartmontools](https://github.com/smartmontools/smartmontools)).
- A warm or an old drive was marked as failing. Only the attributes that foretell a failure do that.

**Power and cost**
- On battery, the number "measured by the battery" had already been divided by the efficiency of the charger. Now it is the measurement,
  and only the cost counts the charger. Plugged in, what goes into the battery is part of the draw.
- The estimate of the wall opens into what was measured, what is assumed for the rest of the PC (yours or the typical one) and what the
  power supply loses. The lines add up to the number of the card, and what isn't measured has "~". It never passes for a wall meter.

**Drivers**
- AMD publishes a separate package for Polaris, Vega and the graphics of the Ryzen 2000 to 5000. An RX 580 was compared with a version
  that doesn't exist for it ([notes](https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-26-12-1-polaris-vega.html)).

**Read again and right as it was**
- Load of the processor: based on time, like the current Task Manager
  ([source](https://www.bleepingcomputer.com/news/microsoft/windows-11-kb5064081-update-clears-up-cpu-usage-metrics-in-task-manager/)).
- 1% low: average of the slowest 1% of the frames. Same definition in the code, in the glossary and in the overlay.
- Bufferbloat: added latency against the median at rest, with the scale of the public tests. Ping, lag source and usage by program.
- Battery wear: full capacity ÷ design capacity, both from the battery itself. Video memory: NVML and the memory manager of Windows.
- Devices with an error: only the connected ones, without the disabled by the person and the codes that aren't failures.
- Virtualization security, TPM, BIOS and memory profiles: read from Windows and from the firmware, never deduced.

**Validated**
- 792 tests of the backend and 203 of the interface, without a failure. The new ones failed on the old code first.
- The answers of 105 commands were checked against the declared types with the real executable, under Wine.
- The screens of energy, memory and calculator were looked at with the readings of two example PCs (`scripts/visual/pc.mjs`), a laptop
  and a desktop, because the build container has no sensors. On the test laptop, Direct3D 12 answered 12_1 for the Intel graphics and 12_2
  for the RTX 3060. The page of the AMD drivers wasn't seen with a real AMD card.

### Optimization: 28 settings, 7 tools and 4 profiles

The tab had six tweaks. It now has the 35 items of the request, in six groups that stay closed until someone opens them, with a search, a
filter (safe or advanced) and four quick profiles. Every state is read from Windows each time, never from the settings of alkaline. Every
change goes through `core::rollback`, shows up in Restore with the value before and after, and is undone one by one or all at once.

A profile opens the exact list of what it would write, line by line, before anything happens. The list is made of the same objects that are
applied afterwards, and a test applies every choice from every state and compares: what was shown is what was written.

| Setting | Level | What it changes | Counts | Source |
|---|---|---|---|---|
| Game Mode | Safe | `AutoGameModeEnabled`, `AllowAutoGameMode` | Now | |
| Game Bar capture off | Safe | `GameDVR_Enabled`, `AppCaptureEnabled` | Now | |
| GPU scheduling (HAGS) | Safe | `HwSchMode`, only where the driver offers it | Restart | |
| Windowed games (flip model) | Safe | `SwapEffectUpgradeEnable` | Now | [Microsoft](https://support.microsoft.com/en-us/topic/3f006843-2c7e-4ed0-9a5e-f9389e535952) |
| Multi-plane overlay (MPO) | Advanced | "Steady" = `OverlayMinFPS 0`; "Off" = `OverlayTestMode 5` | Restart | [Microsoft](https://learn.microsoft.com/en-us/windows/win32/dwm/registry-values), only the first |
| Priority for games (MMCSS) | Safe | `SystemResponsiveness 10` and the `Games` task | Restart | [Microsoft](https://learn.microsoft.com/en-us/windows/win32/procthread/multimedia-class-scheduler-service) |
| CPU time of the active window | Advanced | `Win32PrioritySeparation` 0x26 or 0x18 | Restart | [Microsoft](https://learn.microsoft.com/en-us/archive/blogs/embedded/master-your-quantum) |
| Fullscreen optimizations off | Advanced | `GameDVR_FSEBehaviorMode 2`, `GameDVR_DXGIHonorFSEWindowsCompatible 1` | Now | [DirectX team](https://devblogs.microsoft.com/directx/demystifying-full-screen-optimizations), only the switch of each game |
| Power plan | Safe | Balanced, High performance or the hidden Ultimate Performance | Now | |
| All cores awake | Safe | `CPMINCORES` 100%, plugged in | Now | [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-core-parking-cpmincores) |
| CPU turbo | Advanced | "Efficient" = clock limit (`PROCFREQMAX`); "Off" = `PERFBOOSTMODE 0` | Now | [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-maxfrequency) |
| No brake on background programs | Safe | `PowerThrottlingOff 1` | Restart | [Winaero](https://winaero.com/disable-power-throttling) |
| USB selective suspend off | Safe | The setting of the plan, plugged in | Now | |
| PCI Express power saving off | Safe | `ASPM` off, plugged in | Now | [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/pci-express-settings-link-state-power-management) |
| Fast Startup off | Safe | `HiberbootEnabled 0` | Next shutdown | |
| Hibernation off | Advanced | `powercfg /hibernate off`, with the size of the file shown before | Now | [Eleven Forum](https://www.elevenforum.com/t/specify-hibernation-file-type-as-full-or-reduced-in-windows-11.1955) |
| Fewer NTFS writes | Advanced | `NtfsDisableLastAccessUpdate`, `NtfsDisable8dot3NameCreation` | Restart | [Microsoft](https://learn.microsoft.com/windows-server/administration/windows-commands/fsutil-behavior) |
| Memory compression off | Advanced | What `Disable-MMAgent -MemoryCompression` does | Restart | [Eleven Forum](https://www.elevenforum.com/t/enable-or-disable-memory-compression-in-windows-10-and-windows-11.3555/latest) |
| TCP without waiting (Nagle) | Advanced | `TcpAckFrequency 1`, `TCPNoDelay 1` on the connection in use | Restart | [Microsoft](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/registry-entry-control-tcp-acknowledgment-behavior), only the first |
| Network without the multimedia brake | Advanced | `NetworkThrottlingIndex 0xFFFFFFFF` | Restart | [Mark Russinovich](https://learn.microsoft.com/en-us/archive/blogs/markrussinovich/vista-multimedia-playback-and-network-throughput) |
| Updates without P2P sharing | Safe | `DODownloadMode 0` (policy) | Now | [Microsoft](https://learn.microsoft.com/en-us/windows/deployment/do/waas-delivery-optimization-reference) |
| Mouse acceleration off | Safe | Pointer settings of the account | Now | |
| Accessibility shortcuts off | Safe | Only the shortcuts of Sticky, Filter and Toggle Keys | Now | |
| No volume drop during calls | Safe | `UserDuckingPreference 3` | Sign-in | [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/286017/audio-ducking-stream-attenuation-setting-doesnt-ta) |
| Store apps without background activity | Advanced | `GlobalUserDisabled 1`, `BackgroundAppGlobalToggle 0` | Sign-in | [Eleven Forum](https://www.elevenforum.com/t/enable-or-disable-background-apps-in-windows-11.923/latest) |
| Tips and ads off | Safe | 16 switches of suggestions (`ContentDeliveryManager` and others) | Sign-in | [Eleven Forum](https://elevenforum.com/t/disable-ads-in-windows-11.8004/) |
| Minimum diagnostic data | Safe | `AllowTelemetry`, at the lowest level that the edition accepts | Now | [Microsoft](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-system) |
| No web results in Start | Safe | `BingSearchEnabled 0`, `DisableSearchBoxSuggestions 1` | Sign-in | [Eleven Forum](https://www.elevenforum.com/t/enable-or-disable-bing-web-suggested-search-results-in-windows-search-on-windows-11.5309/latest) |

The tools: standby memory with how much there is before and after, TRIM of the SSDs with the last date that Windows recorded, DNS servers
(Cloudflare, Google, Quad9, or back to automatic) with a measurement of the answer times, power saving of the network cards with only what
each driver really has, the timer of Windows, memory integrity, and 16 optional services with what stops working in each one.

**Where the facts differ from what is usually said.** The texts of the app say this too:
- *Efficient turbo.* The boost modes other than "Disabled" change nothing measurable on current processors
  ([measurements](https://techonramen.com/g-helper-cpu-boost/)). What works is a clock limit, so "Efficient" stops halfway between the base
  clock and the highest turbo. How many degrees it lowers depends on the PC, and no number is promised.
- *`Win32PrioritySeparation` 0x26* is what the default value of Windows already does. It only makes a difference where another program had
  changed it.
- *MMCSS.* Microsoft says that `GPU Priority` and `SFIO Priority` aren't used. What counts is the category and the 10% reserve, and only for
  games that register with that scheduler.
- *MPO.* The famous `OverlayTestMode` isn't documented and is said to be ignored by newer versions
  ([report](https://github.com/RedDot-3ND7355/MPO-GPU-FIX/issues/26)). The app offers first the value that Microsoft documents.
- *Nagle.* Most online games use UDP, where nothing changes.
- *Standby memory and compression.* Windows hands standby memory over by itself, so emptying it rarely helps. Without compression, a PC with
  16 GB writes far more to the page file ([test](https://www.tweaktown.com/guides/11644/i-turned-off-memory-compression-on-my-pc-and-the-numbers-told-a-different-story/index.html)),
  so the setting is only offered from 32 GB up.
- *Timer.* Since Windows 10 2004 each program only sets its own
  ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod)): the panel informs, and there is no button.
- *`*PMARPOffload`* only counts while the PC sleeps, and is marked like that.
- *SysMain.* Microsoft [recommends keeping it](https://learn.microsoft.com/en-us/windows/iot/iot-enterprise/optimize/services). It's in the
  list with that said. Security, update and startup services never are, and the Print Spooler can't be disabled with a real printer.
- *Memory integrity* is only shown, with a link to Windows Security: alkaline doesn't lower the security of the PC.

**Undoing is exact**
- An optimization that writes several values is one item: either everything goes in or nothing does, and one click takes everything out.
- Undoing also takes away the Registry keys that alkaline had to make, when nothing else was put in them, and gives back byte for byte a
  value that was written in an unusual way. Choosing again what was there before is the same as undoing.
- What another program changed meanwhile shows in Restore, on the line of that value.

**Bugs found on the way**, each one with a test:
- One fix of the audit counted as three changes, and one optimization with two values counted twice in the assistant and in the Eco Mode.
- Undoing left empty Registry keys behind. Found by comparing the whole Registry before and after, with the real program.
- When Windows doesn't say which power plan is active, the app assumed Balanced, and would have written there.
- Memory compression showed how it was when Windows started instead of how it is configured.
- `shutdown.exe` ran without its full path, and a power plan of the person could show up as a GUID.
- A missing `Win32PrioritySeparation` appeared as "another value", when it's how Windows works by default.
- The start of a service was always written again as "delayed" or "not delayed", which made a value that the service didn't have.
- With a long list, the option of the restore point was below the part of the dialog that scrolls, out of sight.
- Memory integrity fell back to what the Registry says was chosen, which isn't what is running.

**Validated**
- The tests use a Windows in memory (`core::pretend`): Registry, power plans, services, hibernation, network cards. A change that isn't in it
  is refused, so a test can't reach the Windows of who runs it.
- With the real executable under Wine, on a prefix prepared as an ordinary PC: each setting that Wine has was applied and undone, and the
  whole Registry was exported before and after. The values written are the ones of the preview, and nothing was left behind. The same with
  the four profiles over each other, services and a network card, undone by "Restore all".
- Not seen on a real Windows yet: power plan settings, hibernation, memory compression, TRIM, standby memory, DNS and the accessibility
  shortcuts, which Wine doesn't have. `scripts/hw/admin.mjs --allow-changes` turns each one on and off and compares, when the owner allows it.

### Visual audit of every screen

`scripts/visual/audit.mjs` opens the real interface in Chrome, answered by the real program, and measures the boxes that are on the
screen. Where the test machine has no hardware to read, the readings are the ones of an example PC. A rule never knows which screen it is
looking at, so a new screen is covered from its first day.

- **What it opens**: every screen of the eight pillars, the setup, the command palette and every dialog, in six sizes (960×500 to
  1920×1080, three of them drawn at the 125%, 150% and 200% of Windows), two themes, two languages and six PCs: a
  laptop, a desktop with long names, one in the middle of every test and download, the laptop without Administrator, one that reports
  nothing, and one with hundreds of programs, games, sensors and drivers. The AI screens also with 19 states of the engine: each program,
  closed, starting, empty, on another computer, asking for a key. With `--clicks` it opens every fold, list, tab and menu, presses every
  button, moves every slider and writes a long text in every field. Nothing that a click asks for reaches the program.
- **The mouse and the keyboard** have a walk of their own (`input.mjs`), with the real ones: a button pressed by code answers even with
  something over it. Every control has to be the one under the pointer, get its press, and be reached by the Tab key, in sight and with
  its ring whole, and nothing stays scrolled behind the keyboard. The focus goes into a dialog, to its first field or to "Cancel" when the
  question is about deleting, and back to the button that opened it. The tooltips, the search and the menu of the tabs are used the same
  way.
- **What a change moves without meaning to** is told by `moved.mjs`, which compares each part of every screen between two builds. The room
  that the ring of the focus got had taken 4 px from two lines of the Overview and given 4 px to the rows of seven tables.
- **What answers without Administrator** is a second copy of the program that runs that way (`ALKALINE_STANDARD=1`, test builds only), so
  what is locked, and why, is what an ordinary account sees.
- **The example PCs can't say what the program never says**: what they answered (`--answers`) goes through the same contract check as the
  real commands (`scripts/check-contract.mjs`).
- **What it measures**: texts over texts, controls, borders or another box, such as a second line over the bar below it; texts cut without
  "…" or without a tooltip; anything wider than its place; cards, titles, numbers and charts of the same row that don't end or start
  together; what starts one to four pixels away from the others of its card; a number far from its label or away from its unit; buttons,
  lists and switches out of the middle of their row or taller than their neighbors; rows of a table or of a list with different heights; a
  list that is narrower, or that moves, because of its scroll bar; a button over a scroll bar; charts stretched by a fraction of a pixel;
  the words drawn inside a chart, cut by its edge or over each other; tooltips cut, squeezed or missing; the label that follows the mouse
  over a chart; a sentence whose last word is alone in a line, a space before a period, and an option of a command parted from its hyphen;
  titles twice; raw keys; units twice; contrast. `check.mjs` gives each of the 49 rules a page with its problem, which it has to find, and
  the same page put right, where nothing may be found.
- The memory calculator has a walk of its own (`calculator.mjs`): every model, format and context against nine cards, from none to 96 GB.
  The pages of the phone have another (`phone.mjs`). The overlay and the mini-widget are drawn by the program, so they are measured by a
  test in Rust, in each size of the letters, both languages and every choice of readings.

**Found and fixed**
- Memory calculator: "Usable on the card" was written over the list of models when the model was much larger than the card, the title came
  twice, and the table of the formats was wider than its column at 1360 px.
- AI readiness: the two cards ended at different heights, and a long name took two lines. Names stay in one line, with the rest in the
  tooltip, in every table of the app.
- The first window went behind the taskbar on a screen of 1080 lines at 125%, and at 150% it couldn't be made small enough to fit. The size
  now comes from the room that Windows leaves, and a saved window that no longer fits is brought back.
- The tabs that didn't fit in the window slid out of sight. They are in a menu now, "More".
- Pressing Tab could scroll the whole window, title bar included, and no wheel brought it back.
- Tooltips and notices went behind an open dialog, and a tooltip near the right edge was squeezed into a narrow column.
- The names of the dashed lines were written over the curves of the charts. They are in the legend.
- Everything moved a few pixels to the side between a long screen and a short one, because of the scroll bar.
- Two columns of cards ended at different heights in thirteen screens. Switches, small buttons and check boxes sat off the middle of their
  row, and there were four heights of button where there should be two.
- A PC that reports almost nothing got "100, Excellent" from the Health Audit, with seven items that couldn't be checked. Without most
  of the items, there is no score: it says "Partial", also in the report and in the diagnosis given to the AI.
- The reason for a missing temperature was cut in the middle of the sentence in the cards of the Overview.
- Names as a person says them: "ASUS" and not "ASUSTeK COMPUTER INC." in the picture to share, "8B" and not "8.0B", a processor without
  "with Radeon Graphics", and "Build 26100" when Windows doesn't tell its version.
- The disk map wrote names that were cut after two or three letters. A block shows its name only when it can be recognized.
- The secondary text and the red of the dark theme, and the yellow of the light one, were a little under a contrast of 4.5:1 on the
  lighter backgrounds.
- A list that scrolls was 10 px narrower than the rest of its card, and some of them moved when their bar appeared. The bar now stays over
  the margin of the card, in every list, menu, text field and drawer.
- The first and the last column of every table were 4 px inside the edges of the card, and small buttons without a border up to 28 px.
- In the default window, with everything in use, three pairs of cards ended at different heights: the conversation and its settings, the
  commands of the Playground, and the list of models beside the details of one.
- In a window of 960×500, what a small screen at 200% has: names, reasons and two titles were cut, a table and the drawing of the keyboard
  were wider than their cards, the sidebar and the search lost 10 px to a bar, the buttons of the components started 15 px off,
  the filter of the crashes left 70 px for a title of 120, and the saved benchmarks lost the end of their dates.
- The conversation, the thoughts of a model, the arena and the log go with what is being written, and stay still while somebody reads
  above. The log used to jump to the end.
- The tables of an answer of a model lost the side of each column.
- After a click, the tooltip of a button came back with the words from before it: "Light theme" with the light theme already on. It also
  stayed when the mouse went from the title bar to another window. After a click it's quiet now until the mouse leaves, even when the
  focus comes back to the button by itself, and its words follow the button. What opens under a mouse that doesn't move is quiet too.
- The keyboard lost its place with every dialog, when it closed, and with every switch or button that is off while it works: pressing it
  twice did nothing. Now the focus comes back to them. A form starts in its first field, where Enter confirms, and a question about
  deleting starts on "Cancel". The colors of the lights stayed open over the screen after the keyboard had left them.
- The ring that shows where the keyboard is was cut in ten places, such as the titles with an explanation and the rows of the disk map.
  What comes after a long list went out of sight when the keyboard reached it, because the list grew above it.
- The dialog of a new profile scrolled 6 px on a PC without temperatures.

### Memory, processor and the long bug hunt

All of it on the Alienware, without Administrator and without changing anything in it, with both versions on the same day and in the same
way. Memory is the private working set of alkaline and of the WebView2 processes that it opens, the number of the Task Manager. The CPU is
the share of the whole processor.

| | 1.0.1 | 1.1-b1 | Goal |
|---|---|---|---|
| Open window, first minute | 80.9 and 83.5 MB, 0.301 and 0.181% | 54.0 and 52.0 MB, 0.225 and 0.240% | 65 to 75 MB, 0.15% |
| Open window, a minute after the last key or movement of the mouse | 57.0 and 57.8 MB, 0.331 and 0.299% | 50.1 MB, 0.176% | the same |
| Minimized window | 39.3 and 53.7 MB, 0.288 and 0.174% | 48.6 and 52.5 MB, 0.040 and 0.021% | none |
| Tray, after the window | 5.2 and 4.1 MB, 0.082 and 0.083% | 3.1 and 3.8 MB, 0.025 and 0.017% | 5 to 6 MB, 0.05% |
| Tray, opened with Windows | 32.1 and 2.9 MB, 0.021 and 0.029% | 1.6 and 2.2 MB, 0.025 and 0.014% | 5 to 6 MB, 0.05% |
| Five laps around the 60 screens | not measured | 45 to 58 MB half a minute after a lap, 80.5 MB at the end | no growth |

**How to read it**
- Two rounds of each version, one after the other. The laptop was in use, and other programs took 13 to 73% of the processor, which spreads
  the numbers. The memory that Windows leaves in the RAM varies more than what the app asks for: 137 MB against 150 MB of 1.0.1.
- The goals of memory and of the tray are met, except at the end of the laps, 5 MB above. The goal of the processor with the window open,
  0.15%, only on a quiet PC with nobody at it: 0.139 and 0.154% on the same day. In the first minute both versions are alike.
- The graphics card is at 0.06 to 0.08% with the window open, not at zero as asked: the numbers change every second. Minimized and in the
  tray it is zero, and 1.0.1 went on drawing while minimized.
- The laps leave nothing behind: 563 elements after each one, and the memory of the JavaScript goes from 3.8 to 8.8 MB and comes back to
  6.5. On the same laptop, the test that repeats every reading (`reads_do_not_leak`) finds no handle, thread or drawing object left over.

**Where it comes from**
- Drawing: a chart draws only the points of its window, on the exact pixels of the screen, and leaves the sums of each point to the browser.
  A reading of the Overview costs 13% less than before this round, and 30% less after a minute with nobody at the PC. Then the charts are
  drawn every 5 seconds, until the first key or movement of the mouse, while the numbers go on at the chosen pace. A running test counts
  as somebody there.
- Threads: the profiles, the fans and the sensors of the manufacturer woke up 10 times a second to look at a flag. Now they sleep until
  something happens (`core::bell`).
- What a screen reads and keeps for the next look leaves at an exact time (`core::lease`), and so do the tree of the disk map and the
  pictures of a benchmark. Each canvas gives its memory back when its screen closes.
- Long lists start with 50 rows and grow as the end comes near, in ten screens. Sensors with 400 rows went from 5,990 to 1,071 nodes.
- The window goes to the low level of memory of WebView2 30 s after another program takes its place, or after a minute with nobody at the PC.
  In the tray, alkaline also gives back what it only needed to start: opened with Windows, it kept 30 MB there.
- The memory grew at every lap around the screens. The browser never lets go of the question "is this being printed?", which its own style
  asks for each head of a table: `break-inside: auto` answers it. The compiled code of screens that nobody opens leaves after a minute. And
  what the last screens used goes back to Windows 20 s after the person stays on one, instead of only in the tray. A quick look around
  that ends on the screen where it began counts too.
- Most of that is of the browser, which only looks for it when it hears that the window needs less, so alkaline says it for a moment. Of six
  ways to ask, measured on the laptop, it was the only one that worked: 85.0 MB became 73.0, and 75.2 a minute later. The next ten screens
  opened as fast as before. With nobody at the PC the level stays low, and 89.7 MB became 60.0, and 63.5 a minute later.
- Tried on the laptop and left out, because they gave nothing or cost elsewhere: fewer raster threads, `--optimize-for-size`, `--lite-mode`
  and the GPU inside the browser process.

**Bugs found and fixed**, each one with a test that failed first when a test could reach it

Fans and sensors
- An order to a fan of the motherboard was lost without a word while another monitoring program was using the same bus: the sensor library
  waits 10 ms and gives up. The fan could stay at the last speed after alkaline gave it back. The sensors program now takes the bus first,
  holds it while the fan changes, and tries again what didn't go through.
- A reading that hung while alkaline closed, a fan that refused an order halfway and a driver that refused to take a fan back also left it at
  the last speed. The original state of a fan was replaced when it was taken twice.
- With two similar graphics cards, a fan showed the reading of the first one. A damaged `fans.json` stopped the curves.
- One refused order was told until alkaline was opened again, and "was closed" replaced the reason why the sensors program ended.
- A processor record of an odd size stopped the reading of the CPU.

Undoing and Restore
- Undoing a scheduled task whose program was uninstalled, or going back to a power plan that was deleted, gave an error for ever.
- Undoing only the power plan made the dedicated AI mode look off while its other parts went on.
- The preview of "Competitive" showed a raw error of Windows on a laptop that hides the High Performance plan, and would have left out the
  parking of the cores: it read the settings of a plan that only exists after it is turned on. Now it reads them where they will come from.
- Another power plan also changed the brightness of the screen, and undoing it left a laptop at 70%. Windows keeps a brightness for each
  plan. When the plan changes it also applies the difference between what the energy saver of each one leaves (70% in Balanced, 100% in High
  performance), even with the energy saver off, up to 1.5 s later. The copy that alkaline makes of a plan now takes both numbers from the plan
  in use, so nothing moves. With the plans of the person, alkaline waits for Windows and puts the brightness back. Measured on the Alienware.
- In the window that opens first, the bottom of the message box of the chat was below the edge: the height was a sum that left out the margin
  of the page and the notice of the Standard Mode. Now the conversation takes the room that is left, and the visual audit has a rule for it.
  In the smallest window the two lists of the Arena cut the names of the models: the button goes to the next line instead.
- For up to 20 seconds after llama.cpp was installed, the bar of the engines still said that it wasn't, beside the model that it had open.
- "Back to the Windows default" was said about settings that Windows brings turned on. Options of a network card appeared as numbers of the
  driver, one setting as two or three equal lines, and a list of settings was cut before the part that changed.
- With alkaline opened again and the game still running, its profile wasn't applied.
- The uninstaller left a file behind when asked to delete the data too.

Readings and tests
- The Memory screen didn't count what an integrated graphics card borrows: gigabytes appeared as a few KB.
- A night asleep counted as a delay in the latency test, and went to the bill of an answer of local AI.
- With 5 s between readings, half of the limited time was lost and a late reading broke the line of the charts.
- A chart of the last minutes lost points, changed its old part a little at every reading, and could end before the newest value.
- An anomaly of the Black Box left the list while it went on. After a cancelled cleaning, the next one could show the old numbers.
- A Vulkan driver registered only as a software component didn't count, and one registered twice counted twice.
- The test of long conversations ended without a word with a model made for short ones.
- A model file with absurd numbers in its header gave nonsense.

Programs and devices
- A program that crashed, or that updated into another folder, stayed or came twice in the list of the microphone and the camera, and many
  programs with the microphone hid who used the camera.
- A helper word in the name of a game ("server", "hammer") hid its program. Two programs with the same file name swapped titles.
- Removing a device freed a COM number that another one had. The serial display said "port in use" about its own port.
- Deleting the last model of a folder also took away the folder that the person chose. A model that Ollama keeps in two trees came twice.
- A command, or the name hidden by the anonymous mode, was cut in the wrong place with letters that change size, such as "İ".
- A loose executable said "Installed", and a warning about a moved folder came up when only another copy opened with Windows. A new copy
  said that it opens with Windows when the one that does is another. The setup and the settings now say which one it is.
- A test run with a data folder of its own changed the last options that the person had chosen in the screens of their alkaline.
- A check of the drivers without internet erased the versions, the list of Windows Update and the day of the last check that had worked.
- With Ollama closed, the advice was to open it from the Start menu, beside the button of alkaline that turns it on.
- Two pen drives, mice or controllers of the same model were equal in the list of USB devices, and one of them could be removed. Each one
  now says its serial number, its USB port or its Bluetooth address, and the modes of one phone, which share a serial number, say their
  USB codes. The words with which a driver of Windows describes itself appeared as the maker of a drive.
- With Ollama closed, the list of the Playground said that there was no model, with two of them on the drive. Now it says that Ollama is off.
- A driver blocked by Windows was the only one without a button to copy its code.

What the screens say
- At 125% and 150%, a chart had one pixel more or less than its place, so the browser stretched it at every reading: blur, and work for the
  processor. The moving blocks of the monitor test left the whole pixels at those scales, and the rows of the crash list had two heights.
- Repeated labels on an axis with small values, a label past the edge of its card, two sizes for the same drive, "0 µs" before any measure,
  watts with decimals that nobody measured, memory speed written in two ways, and numbers parted from their units at the end of a line,
  also on the phone and in the answers of a model.
- "Show all" while there was nothing more to show, and a list of devices cut at 40 without a word.
- Things that start or end one to eleven pixels away from the rest of their card, in eight places: the icon of the search, the mark of a
  finished step of the RAM test, the folders of the saved games, a link of the guides, the scale of the memory benchmark, two rows of
  the physics benchmark and of the memory calculator that changed place with the width of a word, and the mark of a profile of
  Optimization that has nothing left to change.
- The result of a stress test repeated the same hardware error, once for each time that Windows had logged it. Now it says how many times.
- In Portuguese, a space before a period in the advice of Bufferbloat, and words for one thing about several: programs that a profile closed,
  COM ports that were freed, threads of the processor with errors.
- The other way around, in both languages: "1 days", "1 threads", "1 of 32 layers fit", and a single component under "Não instalados". Some
  thirty sentences now follow the number, tests of both dictionaries ask it of every new one, and "1.000" in Portuguese is no longer read as one.
- The lowest number in the chart of the mouse was cut in half, and so was the name of a phase of the Bufferbloat test that had just begun.
  A long address took two lines of its ping card and pushed the chart down.
- The shared AI said "412 {tokens|token|tokens}" on the phone, as the dictionary has it, and two times of the chart of the remote dashboard
  touched on a tablet. In the list of AI servers, the words beside alkaline's own left 14 pixels for its name.
- The picture of the card to share, 5.8 MB, was drawn after its screen had already closed, and stayed until the browser cleaned its memory.

**So that they don't come back**
- `core::shake` damages good samples on purpose: 24 readers of files, devices, the network and other programs go on with whatever arrives.
- Every call that changes Windows has a stop in front of it in test builds, and a test reads the sources to find one without it.
- `scripts/visual/leaks.mjs` walks around every screen and tells what it leaves behind, also inside the browser; `scripts/test-sensors.mjs`
  runs the sensors program with a board that is slow, busy, stubborn or stuck.
- `reads_do_not_leak` (108 questions) and `turning_on_and_off` (18 features) end with the same handles, threads and graphics objects.
- With 42 changes applied at once in Wine, undoing them one by one in a random order, and then all of them with one click, left the Registry
  as it was.

### Last checks and packages

- `scripts/build-release.ps1 -Check`: formatting, Clippy without warnings, 959 backend tests (12 more need a real PC or the internet), 277
  interface tests, 7 of the sensors program with a fake board, and the two packages with their checksums.
- The packages themselves on the Alienware, on a Windows desktop of their own, so that nothing showed up on the screen of the person: 957
  backend tests, 60 screens in each language with nothing out of place, 111 commands as the contract says, the engine of the AI installed,
  the arena and three benchmarks, and the profile of a game, Eco Mode and the startup list changed and undone. Windows was the same before
  and after.
- As Administrator, with a build a few commits older: 24 settings, Eco Mode, the DNS, a service, the network card and hibernation applied and
  undone, the deep sensors through PawnIO (65 of 65), the limit of the graphics card, the fans, the standby memory and TRIM. Everything came
  back the same except the brightness, the fault above. It was corrected, and measured again with the final code.
- The visual audit on the final interface: every screen, six PCs, six sizes, two themes and two languages, and once more using every
  control. The mouse and the keyboard went through every button. The pages of the phone, in six sizes, and the memory calculator, with 222
  pairs of its controls, had nothing out of place either, and eight laps around the 60 screens left nothing behind.
- The installer of the release on a clean Windows of GitHub (`ci.yml` with the tag of the release or of its draft): it updates 1.0.1 keeping the
  data and the changes made in Windows, installs, installs over the open program and is removed, with Windows the same before and after. The
  959 backend tests pass there as well.
- The installer in Wine: it installs, installs over itself, opens in the right version and leaves the list of programs when removed. The
  portable, in a folder with accents and spaces: it opens in the Setup Wizard until it's finished or skipped, and never again by itself, and
  everything it writes is beside the program.
- In Wine, each optimization that it accepts applied and undone, and "Restore all": the Registry came back the same every time.
- A real Ollama 0.40.26: chosen without asking, chat, speed measured and memory given back.

### Third internal build

What the owner asked for after using the first internal build. The second one had the same, and the laptop of the tests found two things in
it: the Overview scrolled 19 points, because Windows cuts the window on a screen of 1080 lines at 125%, and half of the memory in use had
no name.

- Overview: every card has a fixed height and fixed lines, so nothing moves when a number grows, and the whole screen fits in the default
  window (1360×880, or the 816 points above the taskbar on a laptop at 125%). The Health Audit shows as many rows as fit.
- What is using the RAM: a card on the Overview with the four largest programs, and the new screen Hardware & Sensors > Memory with every
  program, what Windows keeps compressed, what the graphics card borrows, Windows and its drivers, and what is committed. A program with many processes is one row. Its number is the
  private working set, the same one of the Task Manager.
- Local AI made again in the style of 1.0: one main card in each screen, with the rest in a list of rows that open on a click. Explanations
  moved to an information icon beside the title. Nothing was removed.
- Duller green, amber and red, in the app, the reports, the overlay and the dashboard of the phone, and badges without a tinted background.
- Eleven more AI programs, 20 in all: TextGen, AnythingLLM, Lemonade, InvokeAI, SwarmUI, Fooocus, SD.Next, Stability Matrix, Pinokio,
  SillyTavern and Msty, also when Stability Matrix or Pinokio installed them. Their model folders enter the search.
- The Programs screen shows the model that each program has open, the queue of ComfyUI and a button to free the memory, for the six
  programs that have an official way to do it: Ollama, LM Studio, ComfyUI, TextGen, Lemonade and Stable Diffusion WebUI.

**Validated**
- The second build on the Alienware, without Administrator: 694 backend tests and 171 interface tests, 0 failed. The cards of the Overview kept
  one single layout for 40 s with real readings.
- The third one only in the build container: the same tests, and the Overview at 1360×836, which needs 732 points and has 732. The two
  corrections were not run on the laptop yet.
- Not tried with real copies of the eleven new programs, nor the button that frees memory: only with test servers that answer like them.

### First internal build

**Built**
- A RAM card on the Overview, with modules, channels, slots, timings and what is
  still available; "Always start as Administrator", decided before the window exists and refused at most once per run.
- Components & Drivers, in Settings and in a new step of the Setup Wizard: PawnIO, WebView2, llama.cpp, OpenRGB, the Visual C++ runtime, the
  deep sensors and Vulkan. Downloads resume, every file is checked by signature or SHA-256 before it runs, and Windows asks for permission
  only once for all of them. What needs Administrator is copied to a folder that only administrators can write, and checked again there.
- Local AI, a seventh area with eight screens and 52 features (list in `ROADMAP.md`): score and calculators, managed llama-server, GGUF
  reader, scanner and file tasks, real benchmarks with energy and heat, chat, arena, offline diagnosis, modes, protection, local API,
  sharing on the local network and guides. Nothing there works in the background while its screen is closed, unless the person turned the
  server on.
- Dashboard on the phone made again with the look of the app: the cards of the Overview, light and dark, upright, on its side and on a
  tablet.
- Cleaner: error reports, crash dumps and the Recycle Bin as optional items that start unchecked.

**Bugs of 1.0 fixed**
- Fans: the sensors component read its orders only while it waited for the next reading. On a motherboard that takes longer than that to
  read, a fan was never given back to automatic control, not even when alkaline closed.
- Health Audit, false alarms: "single channel" on Intel since Tiger Lake and on soldered memory, LPDDR below its chip speed, one module in a
  PC with one slot, virtual machines, screens on battery or with the dynamic rate of Windows 11, a GPU still cooling after a game or with
  its fans stopped, large drives with lots of room, recovery partitions, errors that the bus corrected and the Eco Mode of alkaline itself.
- "CPU limited to 99%" now says why it matters, who may want it, and undoes it with one click. "+N issues" opens inside the card.
- Blue screens could be pushed out of the reading by a flood of hardware events.
- A failure inside a callback of Windows (overlay, hotkeys, event tracing) closed the whole app. Now only that call is lost, and it is
  logged.
- After a driver update, or with an external card plugged in later, the readings of the graphics card stayed dead until the app was
  reopened.
- Opening the app could wake up the sleeping card of a laptop, and reading the health of the drives woke up the ones that were asleep.
- The sensors component and the sensors of Alienware didn't come back after a failure or a slow sign-in.
- The CPU load only counted the first 64 logical processors.
- A clock of Windows set back froze the charts and stopped the Black Box until it caught up.
- With readings every 10 s, the sensors were empty part of the time.
- The memory benchmark copied within the graphics card, which gives less than half of the real speed of its memory. Now a shader reads it.
- OpenRGB answers with impossible sizes could take gigabytes of memory. Event tracing could be left open when its thread didn't start.
- The mini-widget dropped across the edge of two monitors came back on the other one after a restart.
- Two cuts in the smallest window, a click on the tray without an answer after a failure, and test folders left in `%TEMP%`.

**Found while building it, before anybody used it**
- Every download failed on a real Windows (Wine accepts what Windows refuses): a file opened only for appending can't change its size.
- Windows destroys a file that is too large for the Recycle Bin even when it says that it can recycle it. The space is now checked first,
  for the whole batch, and a file deleted for good is told.
- The first model of the arena got fewer layers on the card than the second one, because the last reading still counted the model that had
  just closed. The memory is read again before a model opens.
- The tests of the dashboard listened to the network, and Windows created two rules to block them. Now tests only listen to 127.0.0.1.
- One independent review of the whole branch found 2 serious problems, 8 important ones and 12 small ones. All are fixed, each one with a
  test that failed first when a test could reach it:
  - deleting one file of Ollama deleted every model that used it, and the question named only one;
  - when a benchmark ended, the screen showed the oldest result instead of the new one;
  - a damaged model became its own reference in the second check, and a name was enough to call two files identical;
  - the memory calculator answered about another format than the one of the chosen file;
  - "New conversation" in the middle of an answer broke the chat of the phone until it was reloaded;
  - the exposure audit looked only at the strictest network, and could say that nothing was exposed;
  - LM Studio and KoboldCpp imitate the pages of Ollama and passed for it;
  - a model opened by a message stayed in the video memory. Now it leaves after 10 minutes without use, or 20 seconds after the window
    closes;
  - the energy of the answers didn't say when a part of the PC had no reading. Now the numbers show "at least" or "at most";
  - the server and the chat kept the path of a model that had been moved or deleted.
- The time to open a model was only the time to read its drive, less than half of the real one. It now counts the engine and the card, and
  follows the tests of the PC. Reading the file at once opens a model in 40 to 55% less time.
- A minimized window kept receiving the readings, because WebView2 says that its page is still visible until the app says otherwise.
- With the PC dedicated to AI, the Fans screen said that the profile of a game had chosen the curve.
- Counting the Recycle Bin could close the whole app (0xc0000005): the shell was called on a thread without COM of its own, and lost what it
  was using when another thread closed COM. The new test crashed 10 of 10 times without the correction and passed 10 of 10 with it.
- A long AI test that the heat had ended was called good. Now it says that it stopped at the temperature limit.
- One benchmark could make a right estimate of the opening time worse, because its first opening waits for the drive.

**Speed and memory**

All of it on the Alienware, without Administrator. "Before" is 1.0.0 where the journal of that version has the number. The other
numbers come from 1.0.1, which reads and draws like 1.0.0, measured on the same day and in the same way as 1.1.

| | Before | First internal build | Goal |
|---|---|---|---|
| Open window at rest, alkaline and WebView2 | 77 MB, 0.2% of the CPU (1.0.0); 77.9 MB, 0.213% (1.0.1) | 76.0 and 77.1 MB, 0.138 and 0.143% | 80 to 95 MB, 0.2% |
| Minimized window | 32.0 and 53.7 MB, 0.247 and 0.257% (1.0.1) | 6.6 and 6.7 MB, 0.036% | none |
| Tray | 6 MB, 0.05% (1.0.0); 4.1 and 4.3 MB, 0.058 and 0.053% (1.0.1) | 2.6 MB, 0.023% | 6 MB, 0.05% |
| Tray after a tour of every screen | not measured apart | 5.4 MB | 6 MB |
| After three laps around the screens | 110 MB, 48 screens (1.0.0) | 117.4 MB, 56 screens | none |
| One whole reading of the sensors | 9.5 and 9.9 ms, 57 requests to Windows and drivers (1.0.1) | 2.7 to 6.2 ms, 16 to 18 requests | none |
| Speed read from the video memory | 70 to 140 GB/s, copying | 326.65 GB/s, reading with a shader | none |
| Opening a 2.5 GB model whole on the card, with the way of reading of llama.cpp and with the one of alkaline | 4.91 s | 2.24 s | none |

- The PC was in use during the last round, with 14 to 24% of the CPU taken by other programs. Each number is one run of 60 s. A run of 1.0.1
  with the window behind another one was left out of the first row.
- The memory of the open window is the same as before: the gain is in the CPU and in the minimized window.
- The window is drawn without the GPU (`--disable-gpu`), as in 1.0. Its use at rest was not measured apart.
- JavaScript memory: 7.2, 7.8 and 8.6 MB in three laps on the PC, too few to tell. In 20 laps in Chrome it stays between 9.86 and 9.90 MB
  (1.0.1: 7.97 to 8.04 MB, with eight screens fewer). Handles after each lap: 643, 646 and 640. Graphics objects: 19 all the time.

**Where it comes from**
- The backend sends the window only what changed, never faster than the chosen pace, instead of answering a request every second. Only the
  parts of the screen that changed are drawn again.
- The table of sensors is written in place, and the load and memory of the graphics cards come from the statistics of the graphics kernel
  instead of hundreds of performance counters.
- The Local AI screens, their texts, the catalog of models and the components are loaded only when they open.
- Charts stop while the window is hidden, and are drawn every 5 s while it is behind another one. They don't stop there on purpose: a second
  monitor during a game is one of the uses of alkaline.

**Validated on the Alienware, without Administrator**
- 687 backend tests and 170 interface tests, with the settings of Windows compared before and after: the only difference was a service that the
  owner turned on. The app itself was last opened there in ed1ecd8. The
  commits after it change the verdict of the long AI test, the estimate of the opening time and one badge: the tests passed there, and the
  screens were only seen in the build container.
- Real models, qwen3:4b and gemma2:9b: video memory predicted 3.30 and 5.51 GB, measured 3.08 and 5.44; speed predicted 67 to 108 and 13 to 21
  tokens per second, measured 91.0 and 19.6. Opening predicted 2.24 s and measured 2.19 s for the first one. For the second one, which
  doesn't fit on the card, 5.80 s predicted and 8.3 s real until a benchmark is made.
- Update from the published 1.0.0 to 1.1, back to 1.0.0, to 1.1 again and removal, in Wine: settings, history, snapshots, profiles and the
  startup entry stay; the removal takes the program, the AI engine and the shortcuts, and leaves the data.

## 1.0.1 — Lithium

**Fixed**
- On some motherboards (seen on a Gigabyte B760M) the CPU temperature stayed at 28 °C, even at full load. It was the ACPI thermal zone,
  used when there was no CPU sensor. The app now says that there is no reading, and why.
- With that false value, the thermal cutoff of the stress test could never act. Without a CPU sensor, the test now asks first and lasts
  2 minutes at most, and its result says that the heat wasn't checked.
- The thermal validation for new PCs ran without the CPU temperature and still counted as done. Now it refuses to start.

**In the code**: the checks pass with the clippy of Rust 1.99. The test that drags the mini-widget failed now and then because two tests
started a native thread each; only the first start counts now.

**Checked on the Alienware, without Administrator**: 420 backend tests and 78 interface tests, with the startup list, Game Bar and power
plan the same before and after. The sensors component is the file of 1.0.0, because its source didn't change and there is no .NET SDK here.
Not checked yet on the PC with the Gigabyte motherboard.

## International release — English, i18n, Setup Wizard and versioning

**Built**
- `VERSIONING.md` and `core::branding`: display version, codename and channel come from `CARGO_PKG_VERSION`. The title area, Settings,
  the wizard, the reports, `--version` and the internet requests use the same source. Tests compare the three manifests and the
  tables of the document with the code.
- The whole repository in English: documents, comments, scripts, test names and the messages of the sensors component.
- Two languages in everything a person sees, chosen from the language of Windows and changed live: 2,437 interface texts and 1,329
  backend texts in `en` and `pt-BR`, with parity of keys and placeholders checked on both sides. It covers the 48 screens, the command
  palette, tray, overlay, mini-widget, remote dashboard, reports, installer and removal. Old records change language too.
- Setup Wizard in five steps: language, appearance, readings and energy, permissions, summary. It resumes on step 5 after the restart as
  Administrator, and opens again from Settings.
- Temperature in °C or °F and prices in USD, BRL or EUR in the whole app.
- Release script: refuses manifests out of sync and versions outside `VERSIONING.md`, uses the new file names and writes and verifies
  `SHA256SUMS.txt`.
- One-click installer in English and Portuguese, English for every other language.

**Validated in the build container**
- The full gate through `scripts/build-release.ps1 -Check`: formatting, clippy with `-D warnings`, types, 77 interface tests and
  412 backend tests, without failures.
- The 48 screens visited in each language, looking for texts of the other language, raw keys, overflow and console errors.
- The 5 steps of the wizard in both languages and both themes, and a scripted run of the whole flow against the real backend: live
  language change, keyboard, saved values, startup entry created and removed through the restore history, skip and run again.
- 72 of 73 commands match the types of the interface. The other one needs the Event Viewer, which Wine doesn't have.
- Installer and removal with windows on English, Portuguese and German systems in Wine: files, Registry and shortcuts gone at the end.
- Budget against the previous build, side by side: interface with 2.9 MB of JavaScript memory (it was 2.6), the same CPU at rest, and an
  executable 0.8 MB larger. Only the chosen language is loaded, and the wizard only when it opens.

**Bugs fixed on the way**
- The notices about WebView2 and about what the removal couldn't undo showed `\n` instead of a new line.
- Stress test and fan curve showed a temperature difference in °F without the unit and with loose decimals.

**Validated on the Alienware, without Administrator and without changing Windows**
- The 73 commands against the contract, the 48 screens, the wizard and the five window scripts. Nine problems found.
- After the fixes: 78 interface tests and 415 backend tests passed there. The only ones left out turn on the remote dashboard or are
  disabled by default. The active power plan was the same before and after.
- The person's own history (a copy) with titles in both languages and the changes made outside alkaline marked, the same as in the Registry.

**Validated on the Alienware, with the owner's go-ahead for each change**
- Installer (`installer.ps1`): 20 checks, no failure. Silent and with windows, update with the app open, removal undoing the tweaks.
- Full Mode (`admin.mjs`): FPS meter with 135.1 measured for 135.9 delivered and the same 1% low (36); GPU at 1470 MHz with the limit and
  1965 once given back; fans up and back to automatic; HAGS and Eco Mode undone; health of both drives.
- Windows compared before and after: 20 of 20 items the same. The PC was busy, so the latency numbers say nothing about it.
- In the first run the meter showed nothing. The test window was probably covered, which the script didn't record; now it does.

**Bugs fixed after that round**
- Restore showed a tweak as in effect even when Windows already had another value. Now it says "Changed outside alkaline".
- Temperatures with the unit twice in Portuguese. A test now compares the units of both languages.
- A test that undid a failed change set the power plan of the PC to Balanced. In tests, `core::rollback` now refuses every change
  outside the in-memory Registry.
- PCIe & USB warned about the lanes of the laptop GPU, which the audit considers normal, and said that its audio was at maximum.
- The audit said that Win + Alt + R no longer records with that tweak off; VRAM in use counted 150 MB reserved by the driver; the store
  filter left its card; repeated maker in the name of the PC; Minecraft without translation; save paths with mixed slashes; history of
  the Portuguese-only version always in Portuguese.
- A CPU-only stress test recorded a GPU peak of 82 W left over from the 3D scene before it. Measured: the power takes about 5 s to leave
  the readings and the heat takes longer. Now only the part under test has peaks, and power counts after 6 s.

## Stage 1 — Foundation, design system and base telemetry

**Built**
- One typed IPC command (`api`) with a contract checked by a test, `--cli` mode and a development bridge (`--devbridge`).
- Own design system (dark and light), command palette, tray with the window destroyed, single instance and elevation that keeps the open tab.
- Sensor providers: Windows (NT/PDH), NVML/NVAPI, ADL, D3DKMT, manufacturer WMI, battery, and a sidecar with LibreHardwareMonitor.
- Overview with audit, system, PCIe/USB, sensors, graphics card, drives, power and export (HTML, JSON and PNG card, with anonymous mode).

**Validated on the Alienware m15 R6**: 116 MB of RAM with the window open (goal: 120) and 3.6 MB in the tray (goal: 25).

**Bugs fixed in review**: reading the NVIDIA card woke up the idle GPU; `CoInitialize` outside the COM thread; continuous CSS animations spent CPU with the window idle; WebView2 created an unneeded 60 MB GPU process.

## Stage 2 — Diagnostics, Black Box, network and peripherals

**Built**: 15-minute Black Box with crash detection, throttling X-ray, crash translator, driver latency (ETW with Admin and its own measurement without), usage by program, lag source, bufferbloat, bandwidth by program, ping, devices on the network, monitor, mouse, keyboard, controller and audio.

**Validated on the Alienware**: 31 requests checked against the contract and against the tools of Windows. Eight differences found and fixed (ping servers, GPU power limits on a laptop, second router in the lag source and driver names, among others).

## Stage 3 — Stress, benchmarks and snapshots

**Built**
- CPU stress (AVX2, SSE2, integers and mixed, with every calculation checked) and GPU stress (heavy shader in its own window), with a mandatory thermal cutoff decided in the backend.
- Stability check with a history of passes and failures; RAM test with the classic patterns and WHEA watcher.
- Six benchmarks: path tracing, own 3D scene, particle physics, memory and loading, drive without cache, and local AI.
- Named snapshots and a side-by-side comparison, with absolute and percentage difference.

**Bugs fixed in review**: RAM reads measured with prefetch on gave optimistic values; friction in the physics held blocks in the air; the image of one benchmark showed up in the tab of another; clipped keyboard and squeezed audit in 1040 px windows; temperature notes less than 1.5 °C apart showed up as a change.

**Validated on the Alienware**: 41 requests checked against the contract. Open window with 121.7 MB and 0.20% of the CPU; tray with 5.2 MB and 0.03%. The 3D scenes ran on the RTX 3060 (Low 555 FPS, High 160, Ultra 58.7) and the stress test showed the power limit of the card. The PC was compiling other projects, so the memory and drive numbers need to be redone with it idle.

**Fixed after the validation**: the GPU thermal cutoff now also looks at the hottest point of the chip; without a temperature sensor, the screen says that the cutoff can't act and the test lasts 2 minutes at most; the physics got shorter (it took 75 s); a snapshot waits for the PC to cool down before measuring idle; the snapshot list only shows columns with data.

## Stage 4 — Games, overlay and automation

**Built**
- FPS estimate: local database with 87 games, 190 GPUs and 276 CPUs, with a likely range, what limits it, lack of VRAM and an upgrade simulation. HowManyFPS is only asked with the person's own key and on a click.
- Own FPS meter through ETW (DXGI, Direct3D 9 and kernel), without injecting anything into the game. Needs Admin.
- Live and per-session bottleneck detector, with the busiest thread of the game, history and a verdict in words.
- Native overlay (layered window that takes no clicks) with four corners, three sizes, opacity and the Ctrl + Shift + O shortcut.
- Automatic profiles: power plan, overlay and programs closed during the game, given back at the end and after a crash of the app.
- Games and saves: nine stores, real size on disk, save folders with the origin of each one, and cleaning only of items that the game recreates.

**Bugs fixed in review**: on PCs with the High Performance plan hidden, each session created one more copy of the plan (now there is a single copy, which goes away on undo); saves inside the publisher's folder weren't found; "Search again" didn't measure the games again; the overlay preview showed twice the size; the slider had a light dot at its end.

## Stage 5 — Reversible maintenance and thermal control

**Built**
- Windows optimizer with six tweaks, background programs by real RAM use and a one-click restore point. "Restore" lists every change and undoes one or all of them.
- Startup: Registry, folders, scheduled tasks and Store apps in the same place, with the impact measured by Windows itself. It uses the same switch as Task Manager.
- USB and COM: missing devices grouped by product, and stuck COM numbers.
- Cleaner (shaders, temporary files, downloads of Windows Update) that shows the size first and spares what is in use; disk map that reads each folder once, with hard links counted only once.
- Power limit in watts, or by clock when the laptop doesn't accept watts; fan curves with an editor, a source for each sensor, mixed curve and hysteresis; Eco Mode with a shortcut in the tray; BIOS Guide based on the detected processor, memory and motherboard.
- New PC assistant and the option to open with Windows (normal or in Full Mode).

**Fan protection**: from 95 °C on the CPU or 90 °C on the GPU the speed goes to 100%; without a temperature reading for 5 s the control goes back to automatic. A second process watches the app: if it crashes, the fans go back to automatic right away.

**Validated on the Alienware (part 1)**: turning on and undoing left the Registry identical to the original. Window with 116.8 MB and 0.27% of the CPU. The validation showed, and these are already fixed: disk map adding 60 GB too much because of hard links, internal names in Startup, a hidden task that was missing, USB devices split into several rows and Windows components listed as programs.

**Validated on the Alienware (part 2)**: 67 commands with the right contract, Windows identical after undoing, 80.9 MB at rest and 117.6 MB after visiting every screen, between 0.23% and 0.27% of the CPU. Fixed because of it: USB devices without a name, disk map blocks, texts that contradicted each other and a safe floor for the GPU limit.

**Fixed in review**: the dashboard created a Direct3D device just to build the audit, which loaded the Intel driver into the process; the BIOS date showed up in the American format; the test of the busiest thread depended on luck when the cores were full.

## Stage 6 — Ecosystem, audit and packaging

**Built**
- Driver center: installed version of GPU, chipset, network and audio, comparison with the official pages only after a click, faulty devices explained and driver search through Windows Update.
- RGB through OpenRGB (protocol 0 to 5), Corsair iCUE (official library loaded at runtime) and Razer Chroma (local service). Each component, or each of its zones, has an effect, color, brightness and speed. Presets can be picked in a game profile.
- Remote dashboard (off by default): a page for the phone with live readings, opened by QR code, read-only and only for the same network. Changing the code disconnects the devices. The firewall rule is created with one click and shows up in "Restore".
- External display: one line of JSON per second on the COM port, reconnecting when the cable comes back.
- Mini-widget: translucent native window with CPU, GPU, RAM and network. It can be dragged, snaps to the edges, hides in full screen and stays with the app only in the tray.

**Giving the lights back**: the previous state goes to disk before the first color. Turning off, exiting or reopening after a crash gives back exactly the colors from before, zone by zone.

**Validated**
- OpenRGB 1.1 built from the official code, with three of its test components: fixed color, color by zone, rainbow at 25 frames per second, ARGB header with another number of LEDs, server crash, alkaline crash and game profile. The final colors matched the initial ones in every case.
- iCUE and Chroma: only the sequence of calls, against stand-ins written from the official documentation. Corsair's library loads and answers that iCUE isn't open. **Still to validate with Corsair and Razer hardware.**
- Remote dashboard in Chrome with a phone screen, in both themes and in landscape; QR code read by an independent reader from the screen. Wrong code, changed code, busy port and shutdown checked with a WebSocket client.
- Serial port with a virtual cable: sending, pulling the cable, putting it back and turning off. **Still to validate with a real display.**

**Fixed**: changing the number of LEDs of a header made the old colors get lost when given back; driver dates landed one day early in the time zone of Brazil.

### Audit of the 32 features

**What was done**
- Leaks in the interface: 12 laps around the 48 screens, counting timers, listeners, observers, audio and microphone. Nothing is left after leaving a screen, and the JavaScript memory settles at 5.7 MB.
- Leaks in the backend: every reading repeated and 16 features turned on and off several times, counting handles and threads. No growth. Both tests stayed in the project (`cargo test -- --ignored`).
- Corrupt files: 17 data files with 8 kinds of defect (empty, cut, binary, wrong type...). Every command answered, without a crash.
- Random clicks and texts: 3,888 actions on the 48 screens, with a fixed seed to repeat them.
- The 48 screens checked in both themes, with and without results.
- Everything that touches hardware or Windows, or deletes files, was read again.

**Bugs fixed**
- The thermal cutoff treated frozen telemetry as a stable temperature. Now only a new reading counts as a live sensor, for each part.
- Eco Mode failed as a whole if one graphics card refused the limit; game profiles could fail to give everything back after a crash, or if they were turned off with the game open.
- A failure in the fan control now always gives automatic control back.
- Two writes in a row to the same file could run into each other; an antivirus holding the file made the write fail.
- An unreadable restore history was treated as empty. Now it is kept aside and, if it can't be opened, nothing is changed in Windows.
- Internal failures were silent. Now they go to `errors.log` (only on this PC) and the open screen says so.
- Copy buttons without an error notice; Admin notice for someone who was already Admin; a temporary folder just created by an installer could be deleted.
- Phases of the bufferbloat test without a name in the chart; audit title cut in smaller windows.

### Packaging

**Built**
- `scripts/build-release.ps1` makes the portable (.zip) and the installer (.exe) in one go, with the SHA-256 checksums. It runs in Windows PowerShell 5.1 and in PowerShell 7 on Linux. With the .NET SDK it builds and includes the deep sensors; without it the app comes out complete, only with the native providers.
- One-click installer: no pages, no Admin, only for the current person, and it opens the app at the end. On an update, the open version closes the right way, the tweaks stay in effect and a deleted shortcut doesn't come back.
- Removal: always undoes what depends on the app (opening with Windows, firewall rule, profiles, Eco Mode, GPU limit) and, if the person wants, every Windows tweak. What can't be undone is shown first, and in that case the history is kept.
- WebView2 missing on some Windows 10 PCs: the app downloads the official installer, checks Microsoft's signature and only then runs it.
- Licenses of every component in `LICENSES.txt`.

**Validated in Wine**: installation, update with the app open, removal with windows and in silence. Registry, shortcuts, files and tweaks went back to what they were.

**Validated on the Alienware (the files delivered at the time)**
- Defender flagged nothing in the installer or in the portable, and the answers of 73 commands matched the contract.
- Open window: 77 MB and 0.2% of the CPU when it opens; 110 MB after three laps around the 48 screens, without growth of handles or graphics objects. Tray: 6 MB and 0.05% of the CPU.
- Silent installation and removal: files, Registry, shortcuts and startup were the same as before.
- 36 driver packages read, 4 devices with a problem found, mini-widget in the three sizes.

**Validated on the Alienware (Full Mode, with `scripts/hw/admin.mjs`)**
- Temperatures and fans of the Alienware firmware: the speed goes up in the test (CPU from 2310 to 3316 rpm, GPU from 2583 to 3512) and goes back to automatic.
- FPS: 134.9 measured against 135.9 delivered by the test program; 1% low of 36.0 against 34.3.
- Latency by driver, drive usage by program (31.9 MB/s seen in a write of 32), SSD health, crash list and cleaning.
- GPU scheduling and Eco Mode turned on and undone, with Windows identical at the end. No process, session or file was left behind.

**Validated on the Alienware (with a real internet connection)**
- Driver center in 32 s: installed versions, latest NVIDIA version and the pages of Dell and Intel.
- Bufferbloat in 27 s, with 55 MB used, and the download of the WebView2 installer with Microsoft's signature checked.
- `cargo test`: 380 of 384 passed with the PC busy. The four failures were in the tests themselves, fixed later.

**Validated on the Alienware (Full Mode, second time, already fixed)**
- GPU limit at 1470 MHz: at full load the power went down from 73.5 to 42.8 W and back to 75.2 W when released.
- Latency by driver: 22 intervals in a row, none without a DPC. FPS: 135 measured against 135.9 delivered; the same 1% low (36).

**Fixed after that**
- Every internet access failed on a real Windows: the session was closed before the answer was read, and Windows cancels the read. In Wine it worked. It affected the Driver center, bufferbloat, HowManyFPS and the WebView2 installer.
- The laptop RTX 3060 reports a range in watts but refuses the change. The app now notices and limits the clock, also in Eco Mode and in the profiles.
- The latency chart alternated with zeros, because Windows delivers the events in batches. Now each event is placed at the time it happened.
- An old measurement of the startup time looked like the latest one; the RAM power showed up as 0 W on processors that don't measure it.
- Redirected input and output got lost on the command line.
- The name of the program disappeared from the Startup screen in a narrow window.
- The bufferbloat grade came from few answers when the connection got worse, because each ping waited for the previous one. Now the
  pace is fixed, lost packets count and the screen says if the connection was already failing at rest.
- The command line refused PowerShell input, which starts with an invisible mark (BOM).
- The title of the installer came out blurred and the last screen of the removal still said "Deleting the files...".
- On a standard account, Full Mode opens under the account of the administrator who typed the password, and personal tweaks went to
  that account without notice. The interface now shows whose account it is.
- A DLL dropped next to the portable app could get into it. The system ones now only come from the Windows folder.
- With the PC very busy, OpenRGB took long to answer and was treated as an old version, which dropped the connection. Now
  the version comes from the order of the answers, not from a deadline.
- Interrupting `cargo test` halfway left the person's settings changed in Windows (Game Bar recording and the startup list).
  Now the tests write to an area of the Registry of their own, only in memory, which Windows doesn't read.

**Portuguese build of 1.0.0 (4093a98) on the Alienware, without elevation**
- Opens with data on the screens, 64 of 66 sensors with a value, NVML active and `--quit` in 1.1 s. The DLL lock got in the way of nothing.
- `cargo test` interrupted when the person came back: 353 of 394 passed, no failure until then, including the two from before.
- Installer with windows, in the previous package: Windows the same as before and 7.4 s from the click to the window of the app.

**Also fixed**: the final version searched `sensors\` and `icue\` also in the source folder of whoever built it; another program could put there an executable that would run as Admin. The audit title was cut in the narrow card, an Xbox service was listed as a background program and the RGB screen didn't say who already controls the lights.

## Not validated on hardware yet

- Of 1.1: the creation of a restore point, turning Fast Startup, memory compression and telemetry off and on again (the laptop of the tests
  has the three locked), the installation of the drivers of the components, and the dashboard and the AI chat on a real phone.
- AMD cards, iCUE and Chroma with hardware, an external display on a serial port and the installation of WebView2 on a Windows 10 without it.
- Without a digital signature, SmartScreen warns on the first run.
