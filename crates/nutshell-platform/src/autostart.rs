//! Start Nutshell (in the background) when the user logs in.

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    return crate::linux::autostart::set_enabled(enabled);
    #[cfg(windows)]
    return crate::windows::set_autostart(enabled);
    #[cfg(target_os = "macos")]
    return crate::macos::set_autostart(enabled);
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = enabled;
        Ok(())
    }
}

pub fn is_enabled() -> bool {
    #[cfg(target_os = "linux")]
    return crate::linux::autostart::is_enabled();
    #[cfg(windows)]
    return crate::windows::autostart_enabled();
    #[cfg(target_os = "macos")]
    return crate::macos::autostart_enabled();
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    false
}
