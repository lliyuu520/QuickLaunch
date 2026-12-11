//! A few Windows shortcuts a launcher user reaches for often. Each one is a
//! fixed alias; nothing here takes a path or a command line from the UI.

/// Runs a built-in system command. Returns a user-facing error on failure.
pub fn run(id: &str) -> Result<(), String> {
    use std::process::Command;
    let spawn = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法执行：{e}"))
    };
    match id {
        "lock" => {
            let ok = unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() };
            if ok == 0 {
                return Err("锁屏失败".into());
            }
            Ok(())
        }
        // Sign out, sleep and shutdown go through shutdown.exe so the request
        // is the same one Windows itself would show.
        "sign-out" => spawn("shutdown.exe", &["/l"]),
        "sleep" => spawn("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"]),
        "shutdown" => spawn("shutdown.exe", &["/s", "/t", "0"]),
        "restart" => spawn("shutdown.exe", &["/r", "/t", "0"]),
        "empty-recycle-bin" => spawn("powershell.exe", &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Clear-RecycleBin -Force -ErrorAction SilentlyContinue",
        ]),
        "task-manager" => spawn("taskmgr.exe", &[]),
        "env-vars" => spawn("rundll32.exe", &["sysdm.cpl,EditEnvironmentVariables"]),
        "device-manager" => spawn("devmgmt.msc", &[]),
        "control-panel" => spawn("control.exe", &[]),
        "network" => spawn("ncpa.cpl", &[]),
        "printers" => spawn("control.exe", &["printers"]),
        other => Err(format!("未知的系统命令：{other}")),
    }
}
