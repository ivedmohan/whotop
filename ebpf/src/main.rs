//! Counts bytes per socket for every packet entering or leaving the root
//! cgroup, i.e. every process on the machine. Attached as cgroup_skb
//! ingress/egress. `__sk_buff` is stable kernel ABI, so this needs no
//! kernel headers and runs unchanged on any kernel since 4.10.
#![no_std]
#![no_main]

use aya_ebpf::{
    macros::{cgroup_skb, map},
    maps::LruPerCpuHashMap,
    programs::SkBuffContext,
};
#[path = "../../src/collect/net/bpf_types.rs"]
mod bpf_types;
use bpf_types::{AF_INET, AF_INET6, Counters, SockKey};

/// Sockets seen recently. LRU so it cleans itself; per-CPU so no atomics.
#[map]
static TRAFFIC: LruPerCpuHashMap<SockKey, Counters> = LruPerCpuHashMap::with_max_entries(65536, 0);

#[cgroup_skb(ingress)]
pub fn whotop_ingress(ctx: SkBuffContext) -> i32 {
    let _ = count(&ctx, true);
    1 // always allow the packet
}

#[cgroup_skb(egress)]
pub fn whotop_egress(ctx: SkBuffContext) -> i32 {
    let _ = count(&ctx, false);
    1
}

#[inline(always)]
fn put4(dst: &mut [u8; 16], at: usize, v: u32) {
    let b = v.to_ne_bytes();
    dst[at] = b[0];
    dst[at + 1] = b[1];
    dst[at + 2] = b[2];
    dst[at + 3] = b[3];
}

#[inline(always)]
fn count(ctx: &SkBuffContext, ingress: bool) -> Result<(), i64> {
    let skb = &ctx.skb;
    let family = skb.family();
    let mut key = SockKey::ZERO;
    match family {
        AF_INET => {
            put4(&mut key.laddr, 0, skb.local_ipv4());
            put4(&mut key.raddr, 0, skb.remote_ipv4());
        }
        AF_INET6 => {
            let l = skb.local_ipv6();
            let r = skb.remote_ipv6();
            put4(&mut key.laddr, 0, l[0]);
            put4(&mut key.laddr, 4, l[1]);
            put4(&mut key.laddr, 8, l[2]);
            put4(&mut key.laddr, 12, l[3]);
            put4(&mut key.raddr, 0, r[0]);
            put4(&mut key.raddr, 4, r[1]);
            put4(&mut key.raddr, 8, r[2]);
            put4(&mut key.raddr, 12, r[3]);
        }
        _ => return Ok(()),
    }
    key.family = family as u16;
    // The packet starts at the IP header. A v6 socket can carry v4 packets
    // (v4-mapped), so read the version nibble rather than trusting `family`.
    let version = skb.load::<u8>(0)? >> 4;
    key.proto = match version {
        4 => skb.load::<u8>(9)? as u16,
        6 => skb.load::<u8>(6)? as u16,
        _ => return Ok(()),
    };
    // local_port is host order. remote_port is the socket's big-endian dport,
    // which the kernel shifts into the high 16 bits on little-endian hosts, so
    // a 32-bit byte swap yields the port (the usual `bpf_ntohl` idiom).
    key.lport = skb.local_port() as u16;
    key.rport = u32::from_be(skb.remote_port()) as u16;

    let len = skb.len() as u64;
    match TRAFFIC.get_ptr_mut(&key) {
        Some(c) => unsafe {
            if ingress {
                (*c).bytes_in += len;
            } else {
                (*c).bytes_out += len;
            }
        },
        None => {
            let c = Counters {
                bytes_in: if ingress { len } else { 0 },
                bytes_out: if ingress { 0 } else { len },
            };
            TRAFFIC.insert(&key, &c, 0)?;
        }
    }
    Ok(())
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[unsafe(link_section = "license")]
#[unsafe(no_mangle)]
static LICENSE: [u8; 13] = *b"Dual MIT/GPL\0";
