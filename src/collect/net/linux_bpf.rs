//! Linux per-socket byte counters from the embedded eBPF program (see ebpf/).
//! Two cgroup_skb programs on the root cgroup count every packet in and out
//! per socket into a per-CPU LRU map; we read and sum it each tick.
//! Needs CAP_BPF + CAP_NET_ADMIN, in practice `sudo whotop`. Without that,
//! `load` fails and whotop keeps the /proc-only view.

use super::Proto;
use anyhow::{Context, Result, anyhow};
use aya::maps::{MapData, PerCpuHashMap};
use aya::programs::{CgroupSkb, CgroupSkbAttachType, links::CgroupAttachMode};
use aya::{Ebpf, include_bytes_aligned};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Mutex, OnceLock};
use super::bpf_types::{AF_INET, Counters, SockKey};

unsafe impl aya::Pod for SockKey {}
unsafe impl aya::Pod for Counters {}

const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// Join key with the /proc view: v4-mapped v6 addresses are folded to v4 on
/// both sides, unspecified addresses become None (as /proc parsing does).
pub type JoinKey = (Proto, Option<IpAddr>, u16, Option<IpAddr>, u16);

pub struct Traffic {
    _ebpf: Ebpf,
    map: PerCpuHashMap<MapData, SockKey, Counters>,
}

enum State {
    Unloaded,
    Active(Traffic),
    Failed(String),
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::Unloaded))
}

fn load() -> Result<Traffic> {
    // Older kernels account BPF memory against RLIMIT_MEMLOCK.
    let rlim = libc::rlimit { rlim_cur: libc::RLIM_INFINITY, rlim_max: libc::RLIM_INFINITY };
    unsafe { libc::setrlimit(libc::RLIMIT_MEMLOCK, &rlim) };

    let mut ebpf = Ebpf::load(include_bytes_aligned!(concat!(env!("OUT_DIR"), "/whotop-ebpf")))
        .context("loading the eBPF program")?;
    let cgroup = std::fs::File::open(CGROUP_ROOT).with_context(|| format!("opening {CGROUP_ROOT}"))?;
    for (name, dir) in [("whotop_ingress", CgroupSkbAttachType::Ingress), ("whotop_egress", CgroupSkbAttachType::Egress)] {
        let prog: &mut CgroupSkb = ebpf
            .program_mut(name)
            .ok_or_else(|| anyhow!("program {name} missing from the object"))?
            .try_into()?;
        prog.load().with_context(|| format!("loading {name}"))?;
        // Kernels >= 5.7 attach through bpf_link, which is always "multi" and
        // rejects any flag (EINVAL), so ask for none. Older kernels use the
        // legacy attach, where we must say multi or get EBUSY next to systemd.
        if let Err(first) = prog.attach(&cgroup, dir, CgroupAttachMode::Single) {
            prog.attach(&cgroup, dir, CgroupAttachMode::AllowMultiple)
                .with_context(|| format!("attaching {name} to {CGROUP_ROOT} (first attempt: {first})"))?;
        }
    }
    let map = PerCpuHashMap::try_from(ebpf.take_map("TRAFFIC").ok_or_else(|| anyhow!("TRAFFIC map missing"))?)?;
    Ok(Traffic { _ebpf: ebpf, map })
}

/// Load on first use. Returns the counters keyed for joining with /proc rows,
/// or None when eBPF is not active (then `note()` says why).
pub fn counters() -> Option<HashMap<JoinKey, (u64, u64)>> {
    let mut st = state().lock().unwrap();
    if matches!(*st, State::Unloaded) {
        *st = match load() {
            Ok(t) => State::Active(t),
            Err(e) => State::Failed(friendly(&e)),
        };
    }
    let State::Active(t) = &*st else { return None };
    let mut out = HashMap::new();
    for entry in t.map.iter() {
        let Ok((k, per_cpu)) = entry else { continue };
        let (mut i, mut o) = (0u64, 0u64);
        for c in per_cpu.iter() {
            i += c.bytes_in;
            o += c.bytes_out;
        }
        let Some(jk) = join_key(&k) else { continue };
        let e = out.entry(jk).or_insert((0, 0));
        e.0 += i;
        e.1 += o;
    }
    Some(out)
}

/// Why per-connection rates are unavailable, once known.
pub fn note() -> Option<String> {
    match &*state().lock().unwrap() {
        State::Failed(s) => Some(s.clone()),
        State::Unloaded => Some("starting eBPF…".into()),
        State::Active(_) => None,
    }
}

fn friendly(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    if s.contains("Operation not permitted") || s.contains("EPERM") || s.contains("Permission denied") {
        "per-connection rates need root on Linux: run `sudo whotop`".to_string()
    } else {
        format!("eBPF unavailable: {s}")
    }
}

fn addr(family: u16, b: &[u8; 16]) -> Option<IpAddr> {
    let ip = if u32::from(family) == AF_INET {
        IpAddr::V4(Ipv4Addr::new(b[0], b[1], b[2], b[3]))
    } else {
        let v6 = Ipv6Addr::from(*b);
        match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        }
    };
    (!ip.is_unspecified()).then_some(ip)
}

fn join_key(k: &SockKey) -> Option<JoinKey> {
    let proto = match k.proto {
        6 => Proto::Tcp,
        17 => Proto::Udp,
        _ => return None,
    };
    Some((proto, addr(k.family, &k.laddr), k.lport, addr(k.family, &k.raddr), k.rport))
}

/// Same folding for a /proc row.
pub fn fold(ip: Option<IpAddr>) -> Option<IpAddr> {
    match ip {
        Some(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => Some(IpAddr::V4(v4)),
            None => Some(IpAddr::V6(v6)),
        },
        other => other,
    }
}

/// Debug aid (`whotop --bpf-dump`): load, wait, print the raw map entries.
pub fn dump(wait: std::time::Duration) -> Result<String> {
    let t = load()?;
    std::thread::sleep(wait);
    let mut lines = Vec::new();
    let mut n = 0;
    for entry in t.map.iter() {
        let (k, per_cpu) = entry?;
        n += 1;
        let (mut i, mut o) = (0u64, 0u64);
        for c in per_cpu.iter() {
            i += c.bytes_in;
            o += c.bytes_out;
        }
        if lines.len() < 40 {
            lines.push(format!(
                "family={} proto={} lport={} rport={} laddr={:?} raddr={:?} in={} out={} join={:?}",
                k.family, k.proto, k.lport, k.rport, &k.laddr[..4], &k.raddr[..4], i, o, join_key(&k)
            ));
        }
    }
    lines.push(format!("{n} entries"));
    Ok(lines.join("\n"))
}
