//! Windows integration: the installed copy, sign-in, the entry in Settings, and
//! a terminal or message box for a program that has no window.

#[cfg(windows)]
mod imp {
    use std::{
        env, fs, io, os::windows::process::CommandExt, path::Path, path::PathBuf, process::Command,
        thread::sleep, time::Duration,
    };
    use windows_sys::Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_SETFOREGROUND, MessageBoxW},
    };
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\t3-discord";
    const NAME: &str = "t3-discord";
    const DETACHED_PROCESS: u32 = 0x8;

    /// Joins the terminal that launched us. False when started by double-click.
    pub fn attach_terminal() -> bool {
        // SAFETY: no pointers involved; failure is reported through the result.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
    }

    pub fn message(text: &str) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(text), wide("T3 Code on Discord"));
        // SAFETY: both buffers are nul-terminated and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_ICONINFORMATION | MB_SETFOREGROUND,
            );
        }
    }

    /// Where the installed copy lives. Per user, so no administrator prompt.
    pub fn installed() -> Option<PathBuf> {
        env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join(r"Programs\t3-discord\t3-discord.exe"))
    }

    /// Whether this process is the installed copy.
    pub fn is_installed() -> bool {
        let real = |p: PathBuf| p.canonicalize().ok();
        let here = env::current_exe().ok().and_then(real);
        here.is_some() && here == installed().and_then(real)
    }

    /// Puts this program in its place and starts it at sign-in.
    pub fn install() -> io::Result<()> {
        let exe = installed().ok_or(io::ErrorKind::NotFound)?;
        if !is_installed() {
            fs::create_dir_all(exe.parent().expect("a file in a folder"))?;
            copy_over(&env::current_exe()?, &exe)?;
        }
        let (run, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        run.set_value(NAME, &format!("\"{}\" run", exe.display()))?;
        list_in_settings()
    }

    /// A process that just ended keeps its file locked for a moment.
    fn copy_over(from: &Path, to: &Path) -> io::Result<()> {
        let mut tries = 0;
        loop {
            match fs::copy(from, to) {
                Err(_) if tries < 20 => tries += 1,
                done => return done.map(drop),
            }
            sleep(Duration::from_millis(250));
        }
    }

    /// Settings > Apps, with this version and a working Uninstall.
    pub fn list_in_settings() -> io::Result<()> {
        let exe = installed().ok_or(io::ErrorKind::NotFound)?;
        let exe = exe.display();
        let (app, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(APPS)?;
        app.set_value("DisplayName", &"T3 Code on Discord")?;
        app.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
        app.set_value("DisplayIcon", &format!("{exe}"))?;
        app.set_value("Publisher", &"t3-discord")?;
        app.set_value("URLInfoAbout", &env!("CARGO_PKG_REPOSITORY"))?;
        app.set_value("UninstallString", &format!("\"{exe}\" uninstall"))?;
        app.set_value("NoModify", &1u32)?;
        app.set_value("NoRepair", &1u32)
    }

    pub fn forget() -> io::Result<()> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = user.create_subkey(RUN)?;
        missing_is_fine(run.delete_value(NAME))?;
        missing_is_fine(user.delete_subkey_all(APPS))
    }

    /// Deletes the installed copy, also when that is the one running.
    pub fn delete_program() -> io::Result<()> {
        let exe = installed().ok_or(io::ErrorKind::NotFound)?;
        let folder = exe.parent().expect("a file in a folder");
        if is_installed() {
            self_replace::self_delete_outside_path(folder)?;
        } else {
            missing_is_fine(fs::remove_file(&exe))?;
        }
        missing_is_fine(fs::remove_dir(folder))
    }

    pub fn replace_self(with: &Path) -> io::Result<()> {
        self_replace::self_replace(with)
    }

    fn missing_is_fine(r: io::Result<()>) -> io::Result<()> {
        match r {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn start() -> io::Result<()> {
        Command::new(installed().ok_or(io::ErrorKind::NotFound)?)
            .arg("run")
            .creation_flags(DETACHED_PROCESS)
            .spawn()
            .map(drop)
    }
}

/// Elsewhere only `run` and the diagnostics work, which is enough to develop.
#[cfg(not(windows))]
mod imp {
    use std::{io, path::Path, path::PathBuf};

    fn unsupported() -> io::Result<()> {
        Err(io::Error::other(
            "Installing only works on Windows. Use: t3-discord run",
        ))
    }
    pub fn attach_terminal() -> bool {
        true
    }
    pub fn message(_: &str) {}
    pub fn installed() -> Option<PathBuf> {
        None
    }
    pub fn is_installed() -> bool {
        false
    }
    pub fn install() -> io::Result<()> {
        unsupported()
    }
    pub fn list_in_settings() -> io::Result<()> {
        unsupported()
    }
    pub fn forget() -> io::Result<()> {
        unsupported()
    }
    pub fn delete_program() -> io::Result<()> {
        unsupported()
    }
    pub fn replace_self(_: &Path) -> io::Result<()> {
        unsupported()
    }
    pub fn start() -> io::Result<()> {
        unsupported()
    }
}

pub use imp::*;
