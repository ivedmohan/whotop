//! Types shared with the eBPF program. This file is compiled into both the
//! `whotop` binary and `ebpf/` (via `#[path]`), so it must stay no_std and
//! dependency-free. Layouts are fixed: they are BPF map key and value.
#![allow(dead_code)] // the eBPF side uses what user space does not, and vice versa

pub const AF_INET: u32 = 2;
pub const AF_INET6: u32 = 10;

/// One socket, as the kernel sees it. No padding (40 bytes), because it is
/// the key of a BPF hash map and padding bytes would make lookups miss.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SockKey {
    /// AF_INET or AF_INET6 (the socket's family, not the packet's).
    pub family: u16,
    /// IPPROTO_TCP (6) or IPPROTO_UDP (17).
    pub proto: u16,
    /// Host byte order.
    pub lport: u16,
    pub rport: u16,
    /// Network byte order; the first 4 bytes for IPv4.
    pub laddr: [u8; 16],
    pub raddr: [u8; 16],
}

impl SockKey {
    pub const ZERO: SockKey = SockKey { family: 0, proto: 0, lport: 0, rport: 0, laddr: [0; 16], raddr: [0; 16] };
}

/// Cumulative bytes since the entry was created (per CPU, summed in user space).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    pub bytes_in: u64,
    pub bytes_out: u64,
}
