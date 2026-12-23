//! Processes that alkaline never offers to close.

/// Parts of Windows. Ending any of them brings down the session, the desktop or the security.
const WINDOWS: &[&str] = &[
    "applicationframehost.exe",
    "audiodg.exe",
    "backgroundtaskhost.exe",
    "consent.exe",
    "conhost.exe",
    "csrss.exe",
    "ctfmon.exe",
    "dashost.exe",
    "dllhost.exe",
    "dwm.exe",
    "explorer.exe",
    "fontdrvhost.exe",
    "gamelibrary.appservice.exe",
    "logonui.exe",
    "lsaiso.exe",
    "lsass.exe",
    "lsm.exe",
    "memory compression",
    "microsoftstartfeedprovider.exe",
    "mpdefendercoreservice.exe",
    "msmpeng.exe",
    "ngciso.exe",
    "nissrv.exe",
    "registry",
    "runtimebroker.exe",
    "searchhost.exe",
    "searchindexer.exe",
    "secure system",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "services.exe",
    "sgrmbroker.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "sihost.exe",
    "smartscreen.exe",
    "smss.exe",
    "spoolsv.exe",
    "sppsvc.exe",
    "startmenuexperiencehost.exe",
    "svchost.exe",
    "system",
    "systemsettings.exe",
    "taskhostw.exe",
    "taskmgr.exe",
    "textinputhost.exe",
    "tiworker.exe",
    "trustedinstaller.exe",
    "unsecapp.exe",
    "userinit.exe",
    "useroobebroker.exe",
    "vmmem",
    "vmmemwsl",
    "wininit.exe",
    "widgetboard.exe",
    "widgets.exe",
    "widgetservice.exe",
    "winlogon.exe",
    "wlanext.exe",
    "wmiprvse.exe",
    "wudfhost.exe",
];

/// Drivers, security and anti-cheat. Ending them may turn off video, sound or fans, or cause a ban.
const SENSITIVE: &[&str] = &[
    "alkaline",
    "gameinput",
    "msedgewebview2.exe",
    "nvdisplay.container.exe",
    "nvcontainer.exe",
    "atiesrxx.exe",
    "atieclxx.exe",
    "amdfendrsr.exe",
    "igfxem.exe",
    "igfxcuiservice",
    "rtkauduservice64.exe",
    "rtkaudioservice64.exe",
    "ravbg64.exe",
    "nahimicservice.exe",
    "waves",
    "easyanticheat",
    "beservice",
    "vgc.exe",
    "vgtray.exe",
    "faceit",
    "awcc",
    "lenovovantage",
    "armourycrate",
    "asusoptimization",
    "fancontrol",
    "msiafterburner.exe",
    "synTPenh.exe",
    "etdservice.exe",
    "avp.exe",
    "avastsvc.exe",
    "avgsvc.exe",
    "bdservicehost.exe",
    "ekrn.exe",
    "mbam",
    "malwarebytes",
    "avastui.exe",
    "avgui.exe",
    "avpui.exe",
    "bdagent.exe",
    "egui.exe",
    "eguiproxy.exe",
    "norton",
    "nswscsvc.exe",
    "mcafee",
    "mcshield.exe",
    "mfe",
    "sophos",
    "wireguard.exe",
    "openvpn.exe",
    "nordvpn",
    "protonvpn",
    "expressvpn",
    "surfshark",
    "tailscale",
];

/// Tools that usually work without a window. Ending them halfway loses what was being done, and Java also runs games,
/// such as Minecraft.
const WORKING: &[&str] = &[
    "bash.exe",
    "cargo.exe",
    "cl.exe",
    "clang",
    "claude.exe",
    "cmd.exe",
    "com.docker",
    "docker",
    "dotnet.exe",
    "esbuild.exe",
    "ffmpeg.exe",
    "gcc.exe",
    "git.exe",
    "git-",
    "go.exe",
    "java.exe",
    "javaw.exe",
    "link.exe",
    "makecab.exe",
    "msbuild.exe",
    "msiexec.exe",
    "mysqld.exe",
    "ninja.exe",
    "node.exe",
    "openconsole.exe",
    "postgres.exe",
    "powershell.exe",
    "pwsh.exe",
    "python.exe",
    "python3",
    "pythonw.exe",
    "robocopy.exe",
    "rust-analyzer.exe",
    "rustc.exe",
    "rustup.exe",
    "ssh.exe",
    "ssh-agent.exe",
    "vmware-vmx.exe",
    "virtualboxvm.exe",
    "windowsterminal.exe",
    "winget.exe",
    "wsl",
];

pub fn is_windows_process(name: &str) -> bool {
    WINDOWS.contains(&name.to_lowercase().as_str())
}

/// `true` for everything that can't be offered in lists of programs to close.
pub fn is_protected(name: &str) -> bool {
    let n = name.to_lowercase();
    WINDOWS.contains(&n.as_str()) || SENSITIVE.iter().chain(WORKING).any(|s| n.starts_with(&s.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_the_essentials() {
        for p in ["lsass.exe", "CSRSS.EXE", "dwm.exe", "System", "EasyAntiCheat_EOS.exe", "alkaline.exe", "svchost.exe"]
        {
            assert!(is_protected(p), "{p}");
        }
        for p in
            ["Malwarebytes.exe", "mbamtray.exe", "rustc.exe", "cargo.exe", "node.exe", "javaw.exe", "python3.12.exe"]
        {
            assert!(is_protected(p), "{p}");
        }
        for p in ["chrome.exe", "Discord.exe", "OneDrive.exe", "Spotify.exe", "RustDesk.exe"] {
            assert!(!is_protected(p), "{p}");
        }
        assert!(!is_windows_process("msedgewebview2.exe"));
    }
}
