# Versioning

alkaline has two version numbers that always say the same thing:

- a **display version** for people, short and paired with an alkali metal: `alkaline 1.0 — Lithium`;
- a **technical version** for machines, in strict [Semantic Versioning 2.0.0](https://semver.org/).

The technical version is the only source of truth. The display version is always computed from it, in
[`src-tauri/src/core/branding.rs`](src-tauri/src/core/branding.rs), and never typed by hand in the code.

## Update channels

| Channel | Purpose | GitHub Release Flag | Display Example |
|---------|---------|---------------------|-----------------|
| **Base** *(Stable)* | Tested, day-to-day releases. | *Latest* (not pre-release) | `alkaline 1.0 — Lithium` |
| **Reagent** *(Beta / RC)* | New features and field testing before a Base release. | *Pre-release* | `alkaline 1.0-b1 — Lithium` |
| **Volatile** *(Experimental / Nightly — planned)* | Fast continuous-integration builds for testing bleeding-edge work. | *Pre-release* (future) | — |

## Display name and technical version

| Channel | Display Name (UI / Release Title) | Manifests (`Cargo.toml` / `tauri.conf.json` / `package.json`) | Git Tag | GitHub Pre-release |
|---------|-----------------------------------|---------------------------------------------------------------|---------|--------------------|
| **Reagent** *(Beta)* | `alkaline 1.0-b1 — Lithium` | `1.0.0-beta.1` | `v1.0.0-beta.1` | Yes |
| **Reagent** *(RC)* | `alkaline 1.0-rc1 — Lithium` | `1.0.0-rc.1` | `v1.0.0-rc.1` | Yes |
| **Base** *(Stable)* | `alkaline 1.0 — Lithium` | `1.0.0` | `v1.0.0` | No (*Latest*) |
| **Base** *(Patch)* | `alkaline 1.0.1 — Lithium` | `1.0.1` | `v1.0.1` | No |
| **Reagent** *(Next minor)* | `alkaline 1.1-b1 — Sodium` | `1.1.0-beta.1` | `v1.1.0-beta.1` | Yes |
| **Base** *(Stable)* | `alkaline 1.1 — Sodium` | `1.1.0` | `v1.1.0` | No |

A patch of the current stable line is also marked *Latest* on GitHub. Only pre-releases never are.

## Rules

1. **A dot before the pre-release number.** Write `beta.1`, `beta.2`, `beta.10`, `rc.1`. Never `beta1`: without the dot,
   `beta10` would come before `beta2`.
2. **Strict precedence order:**

   ```text
   1.0.0-beta.1 < 1.0.0-beta.2 < 1.0.0-beta.10 < 1.0.0-rc.1 < 1.0.0 < 1.0.1 < 1.1.0-beta.1 < 1.1.0
   ```

3. **SemVer is the single source of truth** in the three Tauri v2 manifests (`src-tauri/Cargo.toml`,
   `src-tauri/tauri.conf.json` and `package.json`) and in the Git tags (`vX.Y.Z` or `vX.Y.Z-prerelease`). Manifests and
   tags never contain spaces, codenames or channel words.
4. **`alkaline` is always lowercase**: interface, window title, documentation, release titles, installer and file names.
   It stays lowercase even at the start of a sentence.
5. **Pre-releases always use the short form with a hyphen**: `1.0-b1`, `1.0-rc1`, `1.1-b1`. `branding.rs` formats it from
   `env!("CARGO_PKG_VERSION")` and hands it to the interface and to the exported reports.
6. **Release files:**

   | File | Name |
   |------|------|
   | One-click installer (NSIS) | `alkaline-X.Y.Z[-prerelease]-setup.exe` |
   | Portable, plug-and-play | `alkaline-X.Y.Z[-prerelease]-portable-win64.zip` |
   | Checksums | `SHA256SUMS.txt` |

7. **The release flag follows the channel**: Base is `prerelease: false` and *Latest*; Reagent is `prerelease: true`.

Which number goes up:

- **Patch** (`1.0.1`): fixes only. Settings, saved files and exported reports keep working.
- **Minor** (`1.1.0`): new features or wider hardware support. Starts a new metal.
- **Major** (`2.0.0`): a change of architecture, or a change that older settings or reports don't survive.

## Codenames

Each line of versions gets one alkali metal, in the order of the periodic table. The metal stays the same for all the
betas, release candidates and patches of that line.

| Minor / Major Line | Codename | Meaning |
|--------------------|----------|---------|
| `1.0` | **Lithium** | Lightest and highest energy density — full foundation of all 32 features with minimal footprint |
| `1.1` | **Sodium** | Reliable and ubiquitous — refinements, expanded hardware compatibility, and optimizations |
| `1.2` | **Potassium** | Core electrolyte of real alkaline cells (KOH) — deeper sensor, thermal, and profile integration |
| `1.3` | **Rubidium** | Atomic clock foundation — extreme precision in telemetry, latency analysis, and benchmarks |
| `1.4` | **Cesium** | Official standard of time and frequency — advanced diagnostics and system automation |
| `2.0` | **Francium** | Reserved for major architecture shifts (e.g., UI engine rewrite or cross-platform support) |

A line without a metal in this table shows only its number. Add the metal here and in `branding.rs` before the first
beta of the line; a test compares both.

## Quick release checklist

Replace `1.0.0` with the version being released.

**1. Version**

- [ ] The same version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `package.json`.
- [ ] `Cargo.lock` and `package-lock.json` updated with it (`cargo check` and `npm install --package-lock-only`).
- [ ] `PROGRESS.md` tells what changed.

**2. Checks**

- [ ] `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
- [ ] `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml`, on a real Windows. It includes the tests of `branding.rs`, which
      compare the three manifests and the tables of this file with the code.
- [ ] `npx tsc --noEmit`
- [ ] `npm test`, which includes the parity of the `en` and `pt-BR` dictionaries
- [ ] `npm run build`

**3. Build**

- [ ] `scripts/build-release.ps1`, on a computer with the .NET SDK, so that the deep sensors go in. Add `-Check` to run
      step 2 as well.
- [ ] `release/` has the installer, the portable zip and `SHA256SUMS.txt`, with the names of rule 6.
- [ ] The display name in Settings → About is the expected one: `alkaline 1.0 — Lithium`.

**4. Tag**

```sh
git tag -a v1.0.0 -m "alkaline 1.0 — Lithium"
git push origin v1.0.0
```

**5. GitHub Release**

```sh
gh release create v1.0.0 --title "alkaline 1.0 — Lithium (Base)" --notes-file notes.md --latest \
  release/alkaline-1.0.0-setup.exe release/alkaline-1.0.0-portable-win64.zip release/SHA256SUMS.txt
```

- [ ] The title follows `alkaline X.Y[-bN|-rcN] — <Codename> (<Channel>)`, such as `alkaline 1.1-b1 — Sodium (Reagent)`.
- [ ] Reagent uses `--prerelease` in place of `--latest`.
- [ ] The files downloaded from the release match `SHA256SUMS.txt`:
      `Get-FileHash alkaline-1.0.0-setup.exe -Algorithm SHA256`.
