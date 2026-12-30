//! Linux syscall helpers shared by Landlock, seccomp and cgroup enforcement.

#[cfg(target_os = "linux")]
pub(crate) fn last_errno() -> i32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(libc::EPERM)
}

#[cfg(target_os = "linux")]
pub(crate) fn set_no_new_privs_raw() -> Result<(), i32> {
    let res = unsafe {
        libc::syscall(
            libc::SYS_prctl,
            libc::PR_SET_NO_NEW_PRIVS,
            1usize,
            0usize,
            0usize,
            0usize,
        )
    };
    if res < 0 { Err(last_errno()) } else { Ok(()) }
}
