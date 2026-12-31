//! Classic seccomp-bpf filter builder and kernel probe.
//!
//! The filter validates the syscall ABI, then returns `EPERM` for a small
//! deny-list of escape/privileged syscalls while allowing normal process and
//! file I/O. `no_new_privs` is set before installing the filter so it works
//! without `CAP_SYS_ADMIN`.

use super::sys::{last_errno, set_no_new_privs_raw};
use crate::types::SandboxAvailability;

pub const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;
pub const SECCOMP_RET_ERRNO: u32 = 0x0005_0000;
pub const SECCOMP_RET_ERRNO_EPERM: u32 = SECCOMP_RET_ERRNO | (libc::EPERM as u32);
pub const SECCOMP_MODE_FILTER: usize = 2;

const BPF_LD_W_ABS: u16 = 0x20;
const BPF_JMP_JEQ_K: u16 = 0x15;
const BPF_JMP_JSET_K: u16 = 0x45;
const BPF_RET_K: u16 = 0x06;
/// x86_64 x32 ABI syscalls carry this bit in `nr` with the same audit arch.
const X32_SYSCALL_BIT: u32 = 0x4000_0000;

const SECCOMP_DATA_NR_OFFSET: u32 = 0;
const SECCOMP_DATA_ARCH_OFFSET: u32 = 4;

pub const AUDIT_ARCH_X86_64: u32 = 0xC000_003E;
pub const AUDIT_ARCH_AARCH64: u32 = 0xC000_00B7;

/// One classic BPF instruction (`struct sock_filter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct BpfInsn {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

/// Syscall ABI targeted by a seccomp filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeccompArch {
    X86_64,
    Aarch64,
}

impl SeccompArch {
    /// Host architecture, when supported by the filter builder.
    pub fn current() -> Option<Self> {
        if cfg!(target_arch = "x86_64") {
            Some(Self::X86_64)
        } else if cfg!(target_arch = "aarch64") {
            Some(Self::Aarch64)
        } else {
            None
        }
    }

    pub fn audit_arch(self) -> u32 {
        match self {
            Self::X86_64 => AUDIT_ARCH_X86_64,
            Self::Aarch64 => AUDIT_ARCH_AARCH64,
        }
    }

    /// Syscalls denied with `EPERM` by the built-in filter, sorted ascending.
    pub fn denied_syscalls(self) -> &'static [u32] {
        match self {
            Self::X86_64 => &[
                101, // ptrace
                155, // pivot_root
                161, // chroot
                163, // acct
                165, // mount
                166, // umount2
                167, // swapon
                168, // swapoff
                169, // reboot
                170, // sethostname
                171, // setdomainname
                175, // init_module
                176, // delete_module
                246, // kexec_load
                248, // add_key
                249, // request_key
                250, // keyctl
                272, // unshare
                298, // perf_event_open
                303, // name_to_handle_at
                304, // open_by_handle_at
                308, // setns
                310, // process_vm_readv
                311, // process_vm_writev
                313, // finit_module
                320, // kexec_file_load
                321, // bpf
                323, // userfaultfd
                435, // clone3
            ],
            Self::Aarch64 => &[
                39,  // umount2
                40,  // mount
                41,  // pivot_root
                51,  // chroot
                89,  // acct
                97,  // unshare
                104, // kexec_load
                105, // init_module
                106, // delete_module
                117, // ptrace
                142, // reboot
                161, // sethostname
                162, // setdomainname
                217, // add_key
                218, // request_key
                219, // keyctl
                224, // swapon
                225, // swapoff
                241, // perf_event_open
                264, // name_to_handle_at
                265, // open_by_handle_at
                268, // setns
                270, // process_vm_readv
                271, // process_vm_writev
                273, // finit_module
                280, // bpf
                282, // userfaultfd
                294, // kexec_file_load
                435, // clone3
            ],
        }
    }
}

/// Build a pure classic BPF filter: ABI check, deny-list -> `EPERM`, else
/// `SECCOMP_RET_ALLOW`.
pub fn build_seccomp_filter(arch: SeccompArch) -> Vec<BpfInsn> {
    // Load arch, reject a mismatched ABI, then load nr and compare the
    // deny-list.
    let mut insns = vec![
        BpfInsn {
            code: BPF_LD_W_ABS,
            jt: 0,
            jf: 0,
            k: SECCOMP_DATA_ARCH_OFFSET,
        },
        BpfInsn {
            code: BPF_JMP_JEQ_K,
            jt: 1,
            jf: 0,
            k: arch.audit_arch(),
        },
        BpfInsn {
            code: BPF_RET_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ERRNO_EPERM,
        },
        BpfInsn {
            code: BPF_LD_W_ABS,
            jt: 0,
            jf: 0,
            k: SECCOMP_DATA_NR_OFFSET,
        },
    ];
    if arch == SeccompArch::X86_64 {
        // Reject the x32 ABI: its syscalls share AUDIT_ARCH_X86_64 and would
        // otherwise fall through the deny list via the 0x4000_0000 bit.
        insns.push(BpfInsn {
            code: BPF_JMP_JSET_K,
            jt: 0,
            jf: 1,
            k: X32_SYSCALL_BIT,
        });
        insns.push(BpfInsn {
            code: BPF_RET_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ERRNO_EPERM,
        });
    }
    for nr in arch.denied_syscalls() {
        insns.push(BpfInsn {
            code: BPF_JMP_JEQ_K,
            jt: 0,
            jf: 1,
            k: *nr,
        });
        insns.push(BpfInsn {
            code: BPF_RET_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ERRNO_EPERM,
        });
    }
    insns.push(BpfInsn {
        code: BPF_RET_K,
        jt: 0,
        jf: 0,
        k: SECCOMP_RET_ALLOW,
    });
    insns
}

/// Prebuilt seccomp filter ready to install in the child process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedSeccomp {
    pub arch: SeccompArch,
    pub insns: Vec<BpfInsn>,
}

impl PreparedSeccomp {
    pub fn new(arch: SeccompArch) -> Self {
        Self {
            arch,
            insns: build_seccomp_filter(arch),
        }
    }

    /// Whether `nr` is denied by this filter.
    pub fn denies(&self, nr: u32) -> bool {
        self.insns
            .iter()
            .any(|insn| insn.code == BPF_JMP_JEQ_K && insn.k == nr && insn.jf == 1)
    }

    /// Install the filter on the current process (call from `pre_exec`).
    /// Returns a raw errno on failure and performs no heap allocation.
    pub fn apply_raw(&self) -> Result<(), i32> {
        #[cfg(target_os = "linux")]
        {
            if self.insns.len() > u16::MAX as usize {
                return Err(libc::EINVAL);
            }
            #[repr(C)]
            struct SockFprog {
                len: u16,
                filter: *const BpfInsn,
            }
            let prog = SockFprog {
                len: self.insns.len() as u16,
                filter: self.insns.as_ptr(),
            };
            set_no_new_privs_raw()?;
            let res = unsafe {
                libc::syscall(
                    libc::SYS_prctl,
                    libc::PR_SET_SECCOMP,
                    SECCOMP_MODE_FILTER,
                    &prog as *const SockFprog as usize,
                    0usize,
                    0usize,
                )
            };
            if res < 0 {
                return Err(last_errno());
            }
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(libc::ENOSYS)
        }
    }
}

/// Probe seccomp support using `prctl(PR_GET_SECCOMP)` (never installs a
/// filter in the probing process).
pub fn probe_seccomp() -> SandboxAvailability {
    #[cfg(target_os = "linux")]
    {
        let res = unsafe {
            libc::syscall(
                libc::SYS_prctl,
                libc::PR_GET_SECCOMP,
                0usize,
                0usize,
                0usize,
                0usize,
            )
        };
        if res >= 0 {
            SandboxAvailability::new("seccomp", true, None, None)
        } else {
            let err = last_errno();
            SandboxAvailability::new(
                "seccomp",
                false,
                None,
                Some(format!(
                    "seccomp is unavailable on this kernel (errno {err}: {})",
                    std::io::Error::from_raw_os_error(err)
                )),
            )
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        SandboxAvailability::new(
            "seccomp",
            false,
            None,
            Some(format!(
                "seccomp requires Linux (host platform: {})",
                std::env::consts::OS
            )),
        )
    }
}
