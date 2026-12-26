//! What alkaline can change in Windows, always with the value that was there before.

use crate::core::error::Res;
use crate::core::fmt::num;
use crate::core::gpuctl;
#[cfg(test)]
use crate::core::pretend;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::sys::{
    compression, devices, display, dns, firewall, hibernation, hotkeys, mouse, nic, power, services, tasks,
};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A reversible change: keeps the target, the exact previous value and the new one.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Registry {
        hive: Hive,
        path: String,
        name: String,
        before: Option<RegValue>,
        after: Option<RegValue>,
        /// The first part of `path` that didn't exist. Undoing takes it away again when nothing else was put there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        made: Option<String>,
    },
    PowerScheme {
        before: String,
        after: String,
    },
    PowerSetting {
        scheme: String,
        subgroup: String,
        setting: String,
        before: (u32, u32),
        after: (u32, u32),
    },
    Mouse {
        before: [i32; 3],
        after: [i32; 3],
    },
    DisplayMode {
        device: String,
        before: display::Mode,
        after: display::Mode,
    },
    ScheduledTask {
        path: String,
        before: bool,
        after: bool,
    },
    /// Scheduled task created by alkaline itself; keeps the whole definition.
    TaskDefinition {
        path: String,
        before: Option<String>,
        after: Option<String>,
    },
    /// Ghost device that was removed; `backup` is the copy of its registry data.
    Device {
        instance_id: String,
        name: String,
        backup: PathBuf,
    },
    /// Power or clock limit of the GPU. Missing = the card's default. The driver forgets it when the PC restarts.
    GpuLimit {
        gpu: String,
        name: String,
        before: Option<f64>,
        after: Option<f64>,
        #[serde(default)]
        unit: gpuctl::Unit,
    },
    /// Local network access allowed for a program in Windows Firewall.
    Firewall {
        app: String,
        /// There were enabled rules blocking it.
        blocked: bool,
    },
    /// How a Windows service starts. Turning it off also stops it, and undoing starts it again if it was running.
    Service {
        name: String,
        label: String,
        before: services::State,
        after: services::Start,
    },
    Hibernation {
        before: hibernation::State,
        after: hibernation::State,
    },
    MemoryCompression {
        before: bool,
        after: bool,
    },
    Dns {
        /// Identifier of the network adapter.
        adapter: String,
        name: String,
        before: dns::Servers,
        after: dns::Servers,
    },
    /// Shortcuts of the accessibility features of the keyboard.
    Hotkeys {
        before: hotkeys::Flags,
        after: hotkeys::Flags,
    },
    /// Power saving option of a network card. The key of its driver may change, and the identifier doesn't.
    Adapter {
        adapter: String,
        name: String,
        option: String,
        /// The option as the driver calls it.
        label: Text,
        before: Option<RegValue>,
        after: Option<RegValue>,
    },
}

/// One change in words: what it is, what was there and what alkaline wrote.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub what: Text,
    /// Where it is: the key of a Registry value.
    pub place: Option<Text>,
    pub before: Text,
    pub after: Text,
}

impl Change {
    pub fn registry(hive: Hive, path: &str, name: &str, after: Option<RegValue>) -> Res<Self> {
        let made = after.as_ref().and_then(|_| reg::missing(hive, path));
        let before = reg::read_exact(hive, path, name)?;
        Ok(Self::Registry { hive, path: path.into(), name: name.into(), before, after, made })
    }

    pub fn power_scheme(after: &str) -> Res<Self> {
        Ok(Self::PowerScheme { before: power::active()?, after: after.into() })
    }

    pub fn power_setting(scheme: &str, subgroup: &str, setting: &str, after: (u32, u32)) -> Res<Self> {
        Ok(Self::PowerSetting {
            scheme: scheme.into(),
            subgroup: subgroup.into(),
            setting: setting.into(),
            before: power::upcoming_setting(scheme, subgroup, setting)?,
            after,
        })
    }

    pub fn mouse(after: [i32; 3]) -> Res<Self> {
        Ok(Self::Mouse { before: mouse::get()?, after })
    }

    pub fn display(device: &str, after: display::Mode) -> Res<Self> {
        Ok(Self::DisplayMode { device: device.into(), before: display::current_mode(device)?, after })
    }

    pub fn task(path: &str, after: bool) -> Res<Self> {
        Ok(Self::ScheduledTask { path: path.into(), before: tasks::is_enabled(path)?, after })
    }

    pub fn task_definition(path: &str, after: Option<String>) -> Self {
        Self::TaskDefinition { path: path.into(), before: tasks::definition(path), after }
    }

    pub fn gpu_limit(gpu: &str, after: Option<f64>) -> Res<Self> {
        let g = gpuctl::find(gpu)?;
        let unit = g.limit.as_ref().map(|l| l.unit).unwrap_or_default();
        Ok(Self::GpuLimit { gpu: gpu.into(), before: g.applied(), name: g.name, after, unit })
    }

    /// One change for each card with an adjustable limit. `f` returns the new value; `None` = the card's default.
    pub fn gpu_limits(f: impl Fn(&gpuctl::Limit) -> Option<f64>) -> Res<Vec<Self>> {
        Ok(gpuctl::list()?
            .into_iter()
            .filter_map(|g| {
                let l = g.limit.as_ref()?;
                let (after, unit) = (f(l), l.unit);
                Some(Self::GpuLimit { before: g.applied(), gpu: g.key, name: g.name, after, unit })
            })
            .collect())
    }

    pub fn firewall(app: &str) -> Res<Self> {
        Ok(Self::Firewall { app: app.into(), blocked: firewall::has_blocks(app)? })
    }

    pub fn service(name: &str, after: services::Start) -> Res<Self> {
        let before = services::state(name)?;
        let before = before.ok_or_else(|| crate::core::ApiError::unsupported(msg::service_missing(name)))?;
        Ok(Self::Service { name: name.into(), label: services::label(name), before, after })
    }

    /// Turning it on again leaves the type and the size of the file to Windows.
    pub fn hibernation(on: bool) -> Self {
        let before = hibernation::state();
        Self::Hibernation { before, after: hibernation::State { on, ..before } }
    }

    pub fn memory_compression(after: bool) -> Res<Self> {
        Ok(Self::MemoryCompression { before: compression::enabled()?, after })
    }

    pub fn dns(adapter: &str, name: &str, after: dns::Servers) -> Self {
        Self::Dns { adapter: adapter.into(), name: name.into(), before: dns::chosen(adapter), after }
    }

    pub fn hotkeys(on: bool) -> Res<Self> {
        let before = hotkeys::get()?;
        Ok(Self::Hotkeys { before, after: hotkeys::with(before, on) })
    }

    /// `name` is the one of the connection, such as "Wi-Fi".
    pub fn adapter(adapter: &str, name: &str, option: &str, saving: bool) -> Res<Self> {
        let label = nic::savings(adapter).into_iter().find(|s| s.id == option).map(|s| s.name);
        Ok(Self::Adapter {
            adapter: adapter.into(),
            name: name.into(),
            option: option.into(),
            label: label.unwrap_or_else(|| Text::plain(option)),
            before: nic::read(adapter, option)?,
            after: nic::value(adapter, option, saving)?,
        })
    }

    #[cfg(test)]
    pub fn apply_for_test(&self) -> Res<()> {
        self.apply()
    }
    #[cfg(test)]
    pub fn revert_for_test(&self) -> Res<()> {
        self.revert()
    }

    /// Goes away by itself when the PC restarts.
    pub(super) fn is_volatile(&self) -> bool {
        matches!(self, Self::GpuLimit { .. })
    }

    pub fn is_noop(&self) -> bool {
        match self {
            Self::Registry { before, after, .. } => same_value(before, after),
            Self::PowerScheme { before, after } => before == after,
            Self::PowerSetting { before, after, .. } => before == after,
            Self::Mouse { before, after } => before == after,
            Self::DisplayMode { before, after, .. } => before == after,
            Self::ScheduledTask { before, after, .. } => before == after,
            Self::TaskDefinition { before, after, .. } => before == after,
            Self::GpuLimit { before, after, .. } => before == after,
            Self::Service { before, after, .. } => before.start == *after,
            Self::Hibernation { before, after } => before.on == after.on,
            Self::MemoryCompression { before, after } => before == after,
            Self::Dns { before, after, .. } => before == after,
            Self::Hotkeys { before, after } => before == after,
            Self::Adapter { before, after, .. } => before == after,
            Self::Device { .. } | Self::Firewall { .. } => false,
        }
    }

    /// What undoing it would change, starting from what Windows has now. Only for the kinds that the optimizations use.
    pub fn undoing(&self) -> Option<Self> {
        match self {
            Self::Registry { hive, path, name, before, .. } => Self::registry(*hive, path, name, before.clone()).ok(),
            Self::PowerScheme { before, .. } => Self::power_scheme(before).ok(),
            Self::PowerSetting { scheme, subgroup, setting, before, .. } => {
                Self::power_setting(scheme, subgroup, setting, *before).ok()
            }
            Self::Mouse { before, .. } => Self::mouse(*before).ok(),
            Self::Hibernation { before, .. } => {
                Some(Self::Hibernation { before: hibernation::state(), after: *before })
            }
            Self::MemoryCompression { before, .. } => Self::memory_compression(*before).ok(),
            Self::Hotkeys { before, .. } => Some(Self::Hotkeys { before: hotkeys::get().ok()?, after: *before }),
            _ => None,
        }
    }

    /// Does undoing this one leave what `other` would write? Only for the kinds that the optimizations with several choices
    /// use.
    pub fn gives_back(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Registry { before, .. }, Self::Registry { after, .. }) => same_value(before, after),
            (Self::PowerScheme { before, .. }, Self::PowerScheme { after, .. }) => before == after,
            (Self::PowerSetting { before, .. }, Self::PowerSetting { after, .. }) => before == after,
            _ => false,
        }
    }

    /// Is the value that alkaline wrote still there? `None` when checking would wake up a sleeping graphics card, is slow or
    /// there is nothing to compare.
    pub(super) fn holds(&self) -> Option<bool> {
        match self {
            Self::Registry { hive, path, name, after, .. } => Some(reg::read(*hive, path, name).ok()? == *after),
            Self::PowerScheme { after, .. } => Some(power::active().ok()? == *after),
            Self::PowerSetting { scheme, subgroup, setting, after, .. } => {
                Some(power::read_setting(scheme, subgroup, setting).ok()? == *after)
            }
            Self::Mouse { after, .. } => Some(mouse::get().ok()? == *after),
            Self::DisplayMode { device, after, .. } => Some(display::current_mode(device).ok()? == *after),
            Self::ScheduledTask { path, after, .. } => Some(tasks::is_enabled(path).ok()? == *after),
            // Windows rewrites the XML in its own way: only whether the task exists can be compared.
            Self::TaskDefinition { path, after, .. } => Some(tasks::definition(path).is_some() == after.is_some()),
            Self::Service { name, after, .. } => Some(services::state(name).ok()??.start == *after),
            Self::Hibernation { after, .. } => Some(hibernation::state().on == after.on),
            Self::Dns { adapter, after, .. } => Some(dns::chosen(adapter) == *after),
            Self::Hotkeys { after, .. } => Some(hotkeys::any_on(hotkeys::get().ok()?) == hotkeys::any_on(*after)),
            Self::Adapter { adapter, option, after, .. } => Some(nic::read(adapter, option).ok()? == *after),
            Self::Device { .. } | Self::GpuLimit { .. } | Self::Firewall { .. } | Self::MemoryCompression { .. } => {
                None
            }
        }
    }

    /// A test only writes to what is in the memory of its own process: anything else would reach the Windows of whoever
    /// runs it.
    #[cfg(test)]
    fn only_in_memory(&self) -> Res<()> {
        match self {
            Self::Registry { .. }
            | Self::PowerScheme { .. }
            | Self::PowerSetting { .. }
            | Self::Mouse { .. }
            | Self::Hibernation { .. }
            | Self::MemoryCompression { .. }
            | Self::Dns { .. }
            | Self::Hotkeys { .. }
            | Self::Adapter { .. } => Ok(()),
            Self::Service { name, .. }
                if pretend::get::<Option<services::State>>(&format!("service:{name}")).is_some() =>
            {
                Ok(())
            }
            Self::ScheduledTask { path, .. } if pretend::get::<Option<bool>>(&format!("task:{path}")).is_some() => {
                Ok(())
            }
            _ => Err(crate::core::ApiError::new(Text::plain(format!("a test tried to change Windows: {self:?}")))),
        }
    }

    pub(super) fn apply(&self) -> Res<()> {
        #[cfg(test)]
        self.only_in_memory()?;
        match self {
            Self::Registry { hive, path, name, after, .. } => set_reg(*hive, path, name, after),
            Self::PowerScheme { after, .. } => power::set_active(after),
            Self::PowerSetting { scheme, subgroup, setting, after, .. } => {
                power::write_setting(scheme, subgroup, setting, after.0, after.1)
            }
            Self::Mouse { after, .. } => mouse::set(*after),
            Self::DisplayMode { device, after, .. } => display::set_mode(device, *after),
            Self::ScheduledTask { path, after, .. } => tasks::set_enabled(path, *after),
            Self::TaskDefinition { path, after, .. } => tasks::define(path, after.as_deref()),
            Self::Device { instance_id, backup, .. } => {
                devices::backup(instance_id, backup)?;
                devices::remove(instance_id)
            }
            Self::GpuLimit { gpu, after, unit, .. } => gpuctl::set_limit(gpu, *after, *unit),
            Self::Firewall { app, .. } => firewall::allow(app),
            Self::Service { name, before, after, .. } => {
                services::set_start(name, *after)?;
                if *after == services::Start::Disabled && before.running {
                    // When Windows refuses, it stops at the next restart.
                    let _ = services::run(name, false);
                }
                Ok(())
            }
            Self::Hibernation { after, .. } => hibernation::set(*after),
            Self::MemoryCompression { after, .. } => compression::set(*after),
            Self::Dns { adapter, after, .. } => dns::set(adapter, after),
            Self::Hotkeys { after, .. } => hotkeys::set(*after),
            Self::Adapter { adapter, option, after, .. } => nic::write(adapter, option, after),
        }
    }

    pub(super) fn revert(&self) -> Res<()> {
        #[cfg(test)]
        self.only_in_memory()?;
        match self {
            Self::Registry { hive, path, name, before, made, .. } => {
                set_reg(*hive, path, name, before)?;
                if let Some(top) = made {
                    reg::remove_empty(*hive, path, top);
                }
                Ok(())
            }
            Self::PowerScheme { before, after } => {
                // The person deleted the original plan in the meantime. Balanced is the one that Windows always has.
                let gone = !power::list().iter().any(|plan| plan.guid == *before);
                power::set_active(before)
                    .or_else(|e| if gone { power::set_active(power::BALANCED) } else { Err(e) })?;
                power::drop_copy(after);
                Ok(())
            }
            Self::PowerSetting { scheme, subgroup, setting, before, .. } => {
                // The plan was deleted, and the setting went with it: there is nothing left to give back.
                if power::read_setting(scheme, subgroup, setting).is_err() {
                    return Ok(());
                }
                power::write_setting(scheme, subgroup, setting, before.0, before.1)
            }
            Self::Mouse { before, .. } => mouse::set(*before),
            Self::DisplayMode { device, before, .. } => display::set_mode(device, *before),
            Self::TaskDefinition { path, before, .. } => tasks::define(path, before.as_deref()),
            Self::Device { instance_id, backup, .. } => devices::restore(instance_id, backup),
            Self::GpuLimit { gpu, before, unit, .. } => gpuctl::set_limit(gpu, *before, *unit),
            Self::Firewall { app, blocked } => firewall::disallow(app, *blocked),
            // What was removed from the PC took its setting along: there is nothing left to give back.
            Self::ScheduledTask { path, .. } if tasks::state(path)?.is_none() => Ok(()),
            Self::Service { name, .. } if services::state(name)?.is_none() => Ok(()),
            Self::Adapter { adapter, .. } if !nic::exists(adapter) => Ok(()),
            Self::ScheduledTask { path, before, .. } => tasks::set_enabled(path, *before),
            Self::Service { name, before, .. } => {
                services::set_start(name, before.start)?;
                if before.running && services::state(name)?.is_some_and(|s| !s.running) {
                    // When it doesn't start now, it starts with Windows, as before.
                    let _ = services::run(name, true);
                }
                Ok(())
            }
            Self::Hibernation { before, .. } => hibernation::set(*before),
            Self::MemoryCompression { before, .. } => compression::set(*before),
            Self::Dns { adapter, before, .. } => dns::set(adapter, before),
            Self::Hotkeys { before, .. } => hotkeys::set(*before),
            Self::Adapter { adapter, option, before, .. } => nic::write(adapter, option, before),
        }
    }

    /// The Registry key that this change made.
    pub(super) fn made(&self) -> Option<(Hive, String)> {
        match self {
            Self::Registry { hive, made: Some(top), .. } => Some((*hive, top.clone())),
            _ => None,
        }
    }

    /// Whoever still has a value inside a key that alkaline made is the one that takes it away.
    pub(super) fn inherit(&mut self, from: Hive, top: &str) {
        let Self::Registry { hive, path, made, .. } = self else { return };
        let inside = path.strip_prefix(top).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'));
        if *hive == from && inside && made.as_ref().is_none_or(|m| m.len() > top.len()) {
            *made = Some(top.into());
        }
    }

    /// Readable description of the target, shown in the history. Two changes to the same thing have the same one.
    pub fn target(&self) -> Text {
        match self {
            Self::Registry { hive, path, name, .. } => Text::plain(format!(r"{}\{path}\{name}", hive.name())),
            Self::PowerScheme { .. } => msg::rollback_power_plan(),
            Self::PowerSetting { scheme, setting, .. } => msg::rollback_power_setting(scheme, setting),
            Self::Mouse { .. } => msg::rollback_mouse(),
            Self::DisplayMode { device, .. } => msg::rollback_display(device),
            Self::ScheduledTask { path, .. } | Self::TaskDefinition { path, .. } => msg::rollback_task(path),
            Self::Device { instance_id, .. } => Text::plain(instance_id),
            Self::GpuLimit { name, .. } => msg::rollback_gpu(name),
            Self::Firewall { app, .. } => msg::rollback_firewall(app),
            Self::Service { name, .. } => msg::rollback_service(name),
            Self::Hibernation { .. } => msg::rollback_hibernation(),
            Self::MemoryCompression { .. } => msg::rollback_compression(),
            // The name of a connection may change; the identifier of the adapter doesn't.
            Self::Dns { adapter, .. } => Text::plain(format!("DNS {adapter}")),
            Self::Hotkeys { .. } => msg::rollback_hotkeys(),
            Self::Adapter { adapter, option, .. } => Text::plain(format!("{option} {adapter}")),
        }
    }

    /// The change in words, for the screens that show it before or after applying.
    pub fn line(&self) -> Line {
        let line = |what: Text, before: Text, after: Text| Line { what, place: None, before, after };
        let same = |before: Text, after: Text| line(self.target(), before, after);
        match self {
            Self::Registry { hive, path, name, before, after, .. } => {
                let key = format!(r"{}\{path}", hive.name());
                let (place, line) = match (name == DX_LIST).then(|| one_of_the_list(before, after)).flatten() {
                    Some([what, a, b]) => (format!(r"{key}\{name}"), line(what, a, b)),
                    None => (key, line(Text::plain(name), value_text(before), value_text(after))),
                };
                Line { place: Some(Text::plain(place)), ..line }
            }
            Self::PowerScheme { before, after } => same(power::name_of(before), power::name_of(after)),
            Self::PowerSetting { scheme, setting, before, after, .. } => {
                let (a, b) = setting_text(setting, *before, *after, power::status().has_battery);
                line(msg::change_in_plan(setting_name(setting), power::name_of(scheme)), a, b)
            }
            Self::Mouse { before, after } => same(on_off(before[2] != 0), on_off(after[2] != 0)),
            Self::DisplayMode { before, after, .. } => {
                let text = |m: &display::Mode| Text::plain(format!("{} × {}, {} Hz", m.width, m.height, m.hz));
                same(text(before), text(after))
            }
            Self::ScheduledTask { before, after, .. } => same(on_off(*before), on_off(*after)),
            Self::TaskDefinition { before, after, .. } => {
                let text = |xml: &Option<String>| {
                    Text::from(if xml.is_some() { Key::change_created } else { Key::change_none })
                };
                same(text(before), text(after))
            }
            Self::Device { name, .. } => line(Text::plain(name), Key::change_listed.into(), Key::change_removed.into()),
            Self::GpuLimit { before, after, unit, .. } => {
                let text = |v: &Option<f64>| match v {
                    None => Key::change_default_limit.into(),
                    Some(v) => Text::plain(match unit {
                        gpuctl::Unit::Watts => format!("{} W", num(*v, 0)),
                        gpuctl::Unit::Percent => format!("{}%", num(*v, 0)),
                        gpuctl::Unit::Mhz => format!("{} MHz", num(*v, 0)),
                    }),
                };
                same(text(before), text(after))
            }
            Self::Firewall { blocked, .. } => {
                let before = if *blocked { Key::change_blocked } else { Key::change_not_allowed };
                same(before.into(), Key::change_allowed.into())
            }
            Self::Service { label, before, after, .. } => {
                line(Text::plain(label), before.start.name().into(), after.name().into())
            }
            Self::Hibernation { before, after } => same(on_off(before.on), on_off(after.on)),
            Self::MemoryCompression { before, after } => same(on_off(*before), on_off(*after)),
            Self::Dns { name, before, after, .. } => line(msg::rollback_dns(name), before.text(), after.text()),
            Self::Hotkeys { before, after } => same(on_off(hotkeys::any_on(*before)), on_off(hotkeys::any_on(*after))),
            Self::Adapter { name, option, label, before, after, .. } => {
                let text = |v: &Option<RegValue>| nic::saves(option, v).map_or_else(|| value_text(v), on_off);
                line(msg::rollback_adapter(label, name), text(before), text(after))
            }
        }
    }
}

fn on_off(on: bool) -> Text {
    Text::from(if on { Key::state_on } else { Key::state_off })
}

/// A single value in which Windows keeps many settings of the graphics, as `Name=1;Other=0;`.
pub const DX_LIST: &str = "DirectXUserGlobalSettings";

/// The name and the two values of the setting that changes between two of these lists, when it's only one.
fn one_of_the_list(before: &Option<RegValue>, after: &Option<RegValue>) -> Option<[Text; 3]> {
    let pairs = |v: &Option<RegValue>| -> Option<Vec<(String, String)>> {
        let list = v.as_ref().map_or(Some(""), RegValue::as_str)?;
        let all = list.split(';').filter(|p| !p.trim().is_empty());
        all.map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect()
    };
    let (a, b) = (pairs(before)?, pairs(after)?);
    let value = |all: &[(String, String)], name: &str| {
        all.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| Text::plain(v))
    };
    let mut changed = a.iter().chain(&b).map(|(k, _)| k).filter(|k| value(&a, k) != value(&b, k));
    let name = changed.next()?;
    let only = changed.all(|k| k.eq_ignore_ascii_case(name));
    let text = |v: Option<Text>| v.unwrap_or_else(|| Key::change_none.into());
    only.then(|| [Text::plain(name), text(value(&a, name)), text(value(&b, name))])
}

/// Do both say the same to the programs that read them?
fn same_value(a: &Option<RegValue>, b: &Option<RegValue>) -> bool {
    a.as_ref().map(RegValue::meaning) == b.as_ref().map(RegValue::meaning)
}

/// A Registry value as the Registry Editor writes it, without the length of the zeros.
fn value_text(v: &Option<RegValue>) -> Text {
    match v.as_ref().map(RegValue::meaning) {
        None => Key::change_none.into(),
        Some(RegValue::Dword(n)) => number(n as u64),
        Some(RegValue::Qword(n)) => number(n),
        Some(RegValue::Sz(s) | RegValue::ExpandSz(s)) if s.is_empty() => Key::change_empty.into(),
        Some(RegValue::Sz(s) | RegValue::ExpandSz(s)) => Text::plain(s),
        Some(RegValue::MultiSz(all)) => Text::plain(all.join(", ")),
        Some(RegValue::Binary(b) | RegValue::Other(_, b)) => msg::change_bytes(b.len() as i64),
    }
}

/// Small numbers are choices (0, 1, 2); the big ones are only recognizable in hexadecimal.
fn number(n: u64) -> Text {
    Text::plain(if n < 10_000 { n.to_string() } else { format!("0x{n:X}") })
}

fn setting_name(setting: &str) -> Text {
    let is = |all: &[&str]| all.contains(&setting);
    Text::from(if is(&power::PROC_MAX_STATES) {
        Key::power_max_state
    } else if is(&power::PROC_MIN_CORES) {
        Key::power_min_cores
    } else if is(&power::PROC_MAX_CLOCKS) {
        Key::power_max_clock
    } else {
        match setting {
            power::PROC_BOOST => Key::power_boost,
            power::PCIE_ASPM => Key::power_pcie,
            power::USB_SUSPEND => Key::power_usb,
            other => return Text::plain(other),
        }
    })
}

/// (before, after). Says "plugged in" or "on battery" only when the two aren't changing together, on a PC with a battery.
fn setting_text(setting: &str, before: (u32, u32), after: (u32, u32), battery: bool) -> (Text, Text) {
    let value = |v: u32| -> Text {
        if power::PROC_MAX_STATES.contains(&setting) || power::PROC_MIN_CORES.contains(&setting) {
            return Text::plain(format!("{v}%"));
        }
        if power::PROC_MAX_CLOCKS.contains(&setting) {
            return if v == 0 { Key::power_no_limit.into() } else { msg::power_mhz(num(v as f64, 0)) };
        }
        match (setting, v) {
            (power::PROC_BOOST | power::PCIE_ASPM | power::USB_SUSPEND, 0) => Key::state_off.into(),
            (power::PROC_BOOST | power::USB_SUSPEND, 1) => Key::state_on.into(),
            (power::PROC_BOOST, 2) => Key::boost_aggressive.into(),
            (power::PROC_BOOST, 3) => Key::boost_efficient.into(),
            (power::PROC_BOOST, 4) => Key::boost_efficient_aggressive.into(),
            (power::PCIE_ASPM, 1) => Key::pcie_moderate.into(),
            (power::PCIE_ASPM, 2) => Key::pcie_maximum.into(),
            _ => Text::plain(v.to_string()),
        }
    };
    let show = |(ac, dc): (u32, u32)| match (before.0 != after.0, before.1 != after.1) {
        _ if !battery => value(ac),
        (true, false) => msg::change_plugged(value(ac)),
        (false, true) => msg::change_battery(value(dc)),
        _ if ac == dc => value(ac),
        _ => msg::change_both(value(ac), value(dc)),
    };
    (show(before), show(after))
}

fn set_reg(hive: Hive, path: &str, name: &str, v: &Option<RegValue>) -> Res<()> {
    match v {
        Some(v) => reg::write(hive, path, name, v)?,
        None => reg::delete_value(hive, path, name)?,
    }
    if hive == Hive::Hkcu && path.eq_ignore_ascii_case("Environment") {
        tell_environment();
    }
    Ok(())
}

/// Programs opened from now on get the new variables, because Explorer reads them again.
fn tell_environment() {
    if cfg!(test) {
        return;
    }
    // A window that doesn't answer would hold everyone back.
    let _ = std::thread::Builder::new().name("environment".into()).spawn(|| unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let what = crate::core::win::wide("Environment");
        let text = LPARAM(what.as_ptr() as isize);
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), text, SMTO_ABORTIFHUNG, 1000, None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{with, Lang, TempUnit};

    fn both(c: &Change) -> [[String; 3]; 2] {
        [Lang::En, Lang::PtBr].map(|l| {
            with(l, TempUnit::C, || {
                let l = c.line();
                [l.what.to_string(), l.before.to_string(), l.after.to_string()]
            })
        })
    }

    #[test]
    fn a_registry_change_in_words() {
        let c = |before, after| Change::Registry {
            hive: Hive::Hklm,
            path: r"SOFTWARE\Microsoft\Windows\Dwm".into(),
            name: "OverlayTestMode".into(),
            before,
            after,
            made: None,
        };
        let [en, pt] = both(&c(None, Some(RegValue::Dword(5))));
        assert_eq!(en, ["OverlayTestMode", "not set", "5"]);
        assert_eq!(c(None, None).line().place.unwrap(), r"HKLM\SOFTWARE\Microsoft\Windows\Dwm");
        assert_eq!(pt[1..], ["não definido", "5"]);
        let [en, _] = both(&c(Some(RegValue::Dword(10)), Some(RegValue::Dword(u32::MAX))));
        assert_eq!(en[1..], ["10", "0xFFFFFFFF"]);
        let [en, _] = both(&c(Some(RegValue::Sz("Medium".into())), Some(RegValue::Sz(String::new()))));
        assert_eq!(en[1..], ["Medium", "empty"]);
        let [en, pt] = both(&c(Some(RegValue::Binary(vec![0; 1])), Some(RegValue::Binary(vec![0; 12]))));
        assert_eq!(
            (&en[1..], &pt[1..]),
            (&["1 byte".into(), "12 bytes".into()][..], &["1 byte".into(), "12 bytes".into()][..])
        );
    }

    #[test]
    fn a_list_of_settings_in_one_value_shows_only_the_one_that_changes() {
        let c = |before: Option<&str>, after: &str| {
            let sz = |s: &str| RegValue::Sz(s.into());
            let (before, after) = (before.map(sz), Some(sz(after)));
            let path = r"Software\Microsoft\DirectX\UserGpuPreferences".into();
            Change::Registry { hive: Hive::Hkcu, path, name: DX_LIST.into(), before, after, made: None }
        };
        let list =
            c(Some("VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;"), "VRROptimizeEnable=0;SwapEffectUpgradeEnable=0;");
        assert_eq!(both(&list)[0], ["SwapEffectUpgradeEnable", "1", "0"]);
        assert!(list.line().place.unwrap().has(r"UserGpuPreferences\DirectXUserGlobalSettings"));
        assert_eq!(both(&c(None, "SwapEffectUpgradeEnable=1;"))[0], ["SwapEffectUpgradeEnable", "not set", "1"]);
        assert_eq!(both(&c(Some("A=1;"), "A=1;B=2;"))[0], ["B", "not set", "2"]);
        // Anything else appears as it is.
        assert_eq!(both(&c(Some("A=1;B=1;"), "A=2;B=2;"))[0], [DX_LIST, "A=1;B=1;", "A=2;B=2;"]);
        assert_eq!(both(&c(Some("strange"), "A=2;"))[0], [DX_LIST, "strange", "A=2;"]);
    }

    #[test]
    fn a_setting_of_the_plan_says_where_it_changes() {
        let show = |lang, setting: &str, before, after, battery| {
            with(lang, TempUnit::C, || {
                let (a, b) = setting_text(setting, before, after, battery);
                [a.to_string(), b.to_string()]
            })
        };
        let en = |setting, before, after| show(Lang::En, setting, before, after, true);
        // Only one of the two sides changes.
        let cores = power::PROC_MIN_CORES[0];
        assert_eq!(en(cores, (10, 10), (100, 10)), ["10% (plugged in)", "100% (plugged in)"]);
        assert_eq!(show(Lang::PtBr, cores, (10, 10), (100, 10), true), ["10% (na tomada)", "100% (na tomada)"]);
        assert_eq!(en(power::PCIE_ASPM, (1, 2), (1, 0)), ["Maximum savings (on battery)", "Off (on battery)"]);
        // Both change to the same thing: no need to name them.
        assert_eq!(en(power::PROC_MAX_CLOCKS[0], (0, 0), (3400, 3400)), ["No limit", "3,400 MHz"]);
        assert_eq!(en(power::PROC_BOOST, (2, 1), (0, 0)), ["Aggressive (plugged in), On (on battery)", "Off"]);
        // A PC without a battery is always plugged in.
        assert_eq!(show(Lang::En, cores, (10, 10), (100, 10), false), ["10%", "100%"]);
        let c = Change::PowerSetting {
            scheme: power::BALANCED.into(),
            subgroup: power::SUB_PROCESSOR.into(),
            setting: cores.into(),
            before: (10, 10),
            after: (100, 10),
        };
        assert!(both(&c)[0][0].starts_with("Cores that stay awake"), "{:?}", both(&c));
    }

    #[test]
    fn the_other_changes_in_words() {
        use services::{Start, State};
        let service = Change::Service {
            name: "MapsBroker".into(),
            label: "Downloaded Maps Manager".into(),
            before: State { start: Start::Delayed, running: false },
            after: Start::Disabled,
        };
        let [en, pt] = both(&service);
        assert_eq!(en, ["Downloaded Maps Manager", "Automatic, delayed", "Disabled"]);
        assert_eq!(pt[1..], ["Automático, com atraso", "Desativado"]);
        let own = dns::Servers { v4: vec!["1.1.1.1".into(), "1.0.0.1".into()], v6: vec![] };
        let [en, pt] = both(&Change::Dns {
            adapter: "{x}".into(),
            name: "Wi-Fi".into(),
            before: dns::Servers::default(),
            after: own,
        });
        assert_eq!(en, ["DNS servers of Wi-Fi", "Automatic", "1.1.1.1, 1.0.0.1"]);
        assert_eq!(pt[1], "Automático");
        let [en, _] = both(&Change::Hotkeys { before: [510, 126, 62], after: [506, 122, 58] });
        assert_eq!(en[1..], ["On", "Off"]);
        let limit = |before, after| Change::GpuLimit {
            gpu: "g".into(),
            name: "RTX 3060".into(),
            before,
            after,
            unit: gpuctl::Unit::Mhz,
        };
        assert_eq!(both(&limit(None, Some(1200.0)))[0][1..], ["The card's default", "1,200 MHz"]);
        let mode = |hz| display::Mode { width: 1920, height: 1080, hz, bpp: 32 };
        let [en, _] = both(&Change::DisplayMode { device: "d".into(), before: mode(60), after: mode(165) });
        assert_eq!(en[1..], ["1920 × 1080, 60 Hz", "1920 × 1080, 165 Hz"]);
    }
}
