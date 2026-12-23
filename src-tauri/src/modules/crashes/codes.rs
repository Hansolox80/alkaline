//! Blue screen codes in plain words. Causes and steps follow Microsoft's documentation and support practice.

pub struct Code {
    pub code: u32,
    pub name: &'static str,
    pub what: Key,
    pub group: Group,
}

/// Groups with causes and steps in common.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Memory,
    Driver,
    Video,
    Disk,
    Hardware,
    Latency,
    System,
    Power,
}

impl Group {
    pub fn causes(self) -> &'static [Key] {
        match self {
            Self::Memory => &[Key::cause_ram_unstable_xmp, Key::cause_driver_writes, Key::cause_system_files],
            Self::Driver => &[Key::cause_driver, Key::cause_antivirus, Key::cause_ram],
            Self::Video => &[Key::cause_video_driver, Key::cause_gpu_overclock, Key::cause_gpu_heat],
            Self::Disk => &[Key::cause_disk, Key::cause_file_system, Key::cause_ssd_firmware],
            Self::Hardware => &[Key::cause_cpu_overclock, Key::cause_cpu_heat, Key::cause_hardware],
            Self::Latency => &[Key::cause_driver_latency, Key::cause_firmware, Key::cause_cpu_stuck],
            Self::System => &[Key::cause_system_files, Key::cause_update, Key::cause_disk_errors],
            Self::Power => &[Key::cause_sleep_driver, Key::cause_bios, Key::cause_usb_power],
        }
    }

    pub fn steps(self) -> &'static [Key] {
        match self {
            Self::Memory => &[Key::step_disable_xmp, Key::step_ram_test, Key::step_sfc],
            Self::Driver => &[Key::step_driver, Key::step_remove_programs, Key::step_rule_out_ram],
            Self::Video => &[Key::step_clean_video_driver, Key::step_gpu_defaults, Key::step_gpu_temps],
            Self::Disk => &[Key::step_disk_health, Key::step_chkdsk, Key::step_ssd_firmware],
            Self::Hardware => &[Key::step_cpu_defaults, Key::step_bios, Key::step_stress],
            Self::Latency => &[Key::step_latency, Key::step_chipset, Key::step_usb],
            Self::System => &[Key::step_dism, Key::step_updates, Key::step_check_disk],
            Self::Power => &[Key::step_all_firmware, Key::step_usb_suspend, Key::step_no_usb],
        }
    }
}

use crate::i18n::Key;
use Group::*;

const CODES: &[Code] = &[
    c(0x0A, "IRQL_NOT_LESS_OR_EQUAL", Key::bsod_0a, Driver),
    c(0x18, "REFERENCE_BY_POINTER", Key::bsod_18, Driver),
    c(0x19, "BAD_POOL_HEADER", Key::bsod_19, Memory),
    c(0x1A, "MEMORY_MANAGEMENT", Key::bsod_1a, Memory),
    c(0x1E, "KMODE_EXCEPTION_NOT_HANDLED", Key::bsod_1e, Driver),
    c(0x24, "NTFS_FILE_SYSTEM", Key::bsod_24, Disk),
    c(0x3B, "SYSTEM_SERVICE_EXCEPTION", Key::bsod_3b, Driver),
    c(0x3D, "INTERRUPT_EXCEPTION_NOT_HANDLED", Key::bsod_3d, Driver),
    c(0x44, "MULTIPLE_IRP_COMPLETE_REQUESTS", Key::bsod_44, Driver),
    c(0x50, "PAGE_FAULT_IN_NONPAGED_AREA", Key::bsod_50, Memory),
    c(0x74, "BAD_SYSTEM_CONFIG_INFO", Key::bsod_74, System),
    c(0x77, "KERNEL_STACK_INPAGE_ERROR", Key::bsod_77, Disk),
    c(0x7A, "KERNEL_DATA_INPAGE_ERROR", Key::bsod_7a, Disk),
    c(0x7B, "INACCESSIBLE_BOOT_DEVICE", Key::bsod_7b, Disk),
    c(0x7E, "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED", Key::bsod_7e, Driver),
    c(0x7F, "UNEXPECTED_KERNEL_MODE_TRAP", Key::bsod_7f, Hardware),
    c(0x80, "NMI_HARDWARE_FAILURE", Key::bsod_80, Hardware),
    c(0x8E, "KERNEL_MODE_EXCEPTION_NOT_HANDLED", Key::bsod_8e, Driver),
    c(0x9F, "DRIVER_POWER_STATE_FAILURE", Key::bsod_9f, Power),
    c(0xA0, "INTERNAL_POWER_ERROR", Key::bsod_a0, Power),
    c(0xBE, "ATTEMPTED_WRITE_TO_READONLY_MEMORY", Key::bsod_be, Driver),
    c(0xC1, "SPECIAL_POOL_DETECTED_MEMORY_CORRUPTION", Key::bsod_c1, Driver),
    c(0xC2, "BAD_POOL_CALLER", Key::bsod_c2, Driver),
    c(0xC4, "DRIVER_VERIFIER_DETECTED_VIOLATION", Key::bsod_c4, Driver),
    c(0xC5, "DRIVER_CORRUPTED_EXPOOL", Key::bsod_c5, Driver),
    c(0xCA, "PNP_DETECTED_FATAL_ERROR", Key::bsod_ca, Driver),
    c(0xCE, "DRIVER_UNLOADED_WITHOUT_CANCELLING_PENDING_OPERATIONS", Key::bsod_ce, Driver),
    c(0xD1, "DRIVER_IRQL_NOT_LESS_OR_EQUAL", Key::bsod_0a, Driver),
    c(0xD5, "DRIVER_PAGE_FAULT_IN_FREED_SPECIAL_POOL", Key::bsod_d5, Driver),
    c(0xDA, "SYSTEM_PTE_MISUSE", Key::bsod_da, Driver),
    c(0xEA, "THREAD_STUCK_IN_DEVICE_DRIVER", Key::bsod_ea, Video),
    c(0xEF, "CRITICAL_PROCESS_DIED", Key::bsod_ef, System),
    c(0xF4, "CRITICAL_OBJECT_TERMINATION", Key::bsod_f4, Disk),
    c(0xF7, "DRIVER_OVERRAN_STACK_BUFFER", Key::bsod_f7, Driver),
    c(0xFC, "ATTEMPTED_EXECUTE_OF_NOEXECUTE_MEMORY", Key::bsod_fc, Driver),
    c(0x101, "CLOCK_WATCHDOG_TIMEOUT", Key::bsod_101, Hardware),
    c(0x109, "CRITICAL_STRUCTURE_CORRUPTION", Key::bsod_109, Memory),
    c(0x10D, "WDF_VIOLATION", Key::bsod_10d, Driver),
    c(0x10E, "VIDEO_MEMORY_MANAGEMENT_INTERNAL", Key::bsod_10e, Video),
    c(0x113, "VIDEO_DXGKRNL_FATAL_ERROR", Key::bsod_113, Video),
    c(0x116, "VIDEO_TDR_FAILURE", Key::bsod_116, Video),
    c(0x117, "VIDEO_TDR_TIMEOUT_DETECTED", Key::bsod_117, Video),
    c(0x119, "VIDEO_SCHEDULER_INTERNAL_ERROR", Key::bsod_119, Video),
    c(0x122, "WHEA_INTERNAL_ERROR", Key::bsod_122, Hardware),
    c(0x124, "WHEA_UNCORRECTABLE_ERROR", Key::bsod_124, Hardware),
    c(0x12B, "FAULTY_HARDWARE_CORRUPTED_PAGE", Key::bsod_12b, Memory),
    c(0x133, "DPC_WATCHDOG_VIOLATION", Key::bsod_133, Latency),
    c(0x139, "KERNEL_SECURITY_CHECK_FAILURE", Key::bsod_139, Driver),
    c(0x13A, "KERNEL_MODE_HEAP_CORRUPTION", Key::bsod_13a, Driver),
    c(0x141, "VIDEO_ENGINE_TIMEOUT_DETECTED", Key::bsod_141, Video),
    c(0x144, "BUGCODE_USB3_DRIVER", Key::bsod_144, Driver),
    c(0x14F, "PDC_WATCHDOG_TIMEOUT", Key::bsod_14f, Power),
    c(0x154, "UNEXPECTED_STORE_EXCEPTION", Key::bsod_154, Disk),
    c(0x15F, "CONNECTED_STANDBY_WATCHDOG_TIMEOUT_LIVEDUMP", Key::bsod_15f, Power),
    c(0x16F, "FLTMGR_FILE_SYSTEM", Key::bsod_16f, Driver),
    c(0x17E, "MICROCODE_REVISION_MISMATCH", Key::bsod_17e, Hardware),
    c(0x192, "KERNEL_AUTO_BOOST_LOCK_ACQUISITION_WITH_RAISED_IRQL", Key::bsod_192, Driver),
    c(0x193, "VIDEO_DXGKRNL_LIVEDUMP", Key::bsod_193, Video),
    c(0x1A8, "PROCESSOR_DRIVER_INTERNAL", Key::bsod_1a8, Hardware),
    c(0x1CA, "SYNTHETIC_WATCHDOG_TIMEOUT", Key::bsod_1ca, Hardware),
    c(0x1E3, "INVALID_THREAD_AFFINITY_STATE", Key::bsod_1e3, Driver),
    c(0xC000021A, "WINLOGON_FATAL_ERROR", Key::bsod_c000021a, System),
];

const fn c(code: u32, name: &'static str, what: Key, group: Group) -> Code {
    Code { code, name, what, group }
}

pub fn lookup(code: u32) -> Option<&'static Code> {
    // 0x1000007E is the minidump variant of 0x7E.
    let base = if code >> 28 == 1 { code & 0x0FFF_FFFF } else { code };
    CODES.iter().find(|c| c.code == base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_repeated_codes() {
        for (i, a) in CODES.iter().enumerate() {
            assert!(CODES[i + 1..].iter().all(|b| b.code != a.code), "{:#x}", a.code);
        }
    }

    #[test]
    fn minidump_variant() {
        assert_eq!(lookup(0x1000007E).unwrap().name, "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED");
        assert_eq!(lookup(0x116).unwrap().group, Group::Video);
        assert!(lookup(0xDEAD).is_none());
    }
}
