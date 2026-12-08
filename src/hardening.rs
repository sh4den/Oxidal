//! Keeps other processes running as the same user from reading Oxidal's memory, where the
//! unlocked data key and decrypted secrets live. Skipped in debug builds so debuggers attach.

pub fn harden_process() {
    if cfg!(debug_assertions) {
        return;
    }
    #[cfg(windows)]
    let _ = secmem_proc::components::set_default_dacl_winapi();
    #[cfg(target_os = "macos")]
    let _ = secmem_proc::components::disable_tracing_prctl();
    // Portals identify sandboxed apps through /proc/<pid>/root, which a non-dumpable process hides.
    #[cfg(target_os = "linux")]
    if std::env::var_os("FLATPAK_ID").is_none() && std::env::var_os("SNAP").is_none() {
        let _ = secmem_proc::components::disable_tracing_prctl();
    }
}
