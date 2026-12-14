//! Open files, folders, and URLs with the platform's default handler.

use std::ffi::OsStr;
use std::process::Command;

/// Hand `target` to the desktop's default handler. Spawns and returns without
/// waiting, so opening a folder never blocks the UI thread.
pub(crate) fn open_external(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    let target = target.as_ref();

    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(target).spawn().map(|_| ())
    }

    #[cfg(target_os = "windows")]
    {
        // ShellExecute through url.dll handles URLs, files, and folders without
        // going through `cmd`, so `&` in OAuth query strings is not re-parsed.
        Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(target)
            .spawn()
            .map(|_| ())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(target).spawn().map(|_| ())
    }
}