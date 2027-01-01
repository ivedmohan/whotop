# whotop v0.2: live traffic per connection on Linux (eBPF)

Goal, in the reviewer's words: "whotop showing live traffic per connection on Linux with eBPF". Today Linux lists
connections from /proc/net with no byte counters (has_bytes = false); macOS gets counters from nettop.
Target: same table on Linux as on macOS, with ↓/s ↑/s and totals per socket, updated every tick.

## Approach (decided 2027-01-01, implemented)
- eBPF via **aya** (pure Rust: `aya` userspace, `aya-ebpf` kernel side). No C, no libbpf at runtime.
- Two `cgroup_skb` programs (ingress, egress) on the root cgroup, not kprobes. Reason: kprobes on
  `tcp_sendmsg` would need `struct sock` field offsets; Rust/bpf-linker cannot emit CO-RE relocations, so
  the object would be pinned to the build kernel's layout. `__sk_buff` (family, local/remote ip and port,
  len) is stable UAPI, so one object runs on any kernel >= 4.10 with cgroup v2.
  - key: `SockKey { family, proto, lport, rport, laddr[16], raddr[16] }` (40 bytes, no padding),
  - value: `Counters { bytes_in, bytes_out }` in an `LruPerCpuHashMap` (65536 entries; per-CPU so no atomics,
    summed in user space; LRU so it self-cleans).
  - L4 protocol read from the IP header (`bpf_skb_load_bytes`), version nibble first because a v6 socket can
    carry v4-mapped packets. `remote_port` is big-endian in the low 16 bits (documented `__sk_buff` quirk).
- Userspace (`src/collect/net/linux_bpf.rs`): every tick, iterate the map, sum per CPU, fold v4-mapped v6 to v4,
  and join onto the /proc rows by (proto, local, lport, remote, rport). The existing rate code works unchanged.
- The object is embedded with `include_bytes_aligned!`. `build.rs` compiles `ebpf/` when nightly + bpf-linker are
  present and refreshes `bpf/whotop-ebpf.o`; otherwise (e.g. `cargo install whotop`) it uses that committed copy.
  Shared types live in one file, `src/collect/net/bpf_types.rs`, included by both crates via `#[path]`.
- `whotop --once` prints one text sample (no TUI) for SSH, scripts and CI.

## Privileges
- Loading needs CAP_BPF, attaching to the cgroup needs CAP_NET_ADMIN: `sudo whotop`. On EPERM whotop keeps
  the /proc-only view and the connections title says "(per-connection rates need root on Linux: run `sudo whotop`)".
- setcap is not enough on its own for cgroup attach on most distros; not shipped.

## Kernel compatibility
- cgroup v2 mounted at /sys/fs/cgroup and kernel >= 4.10 (LRU per-CPU hash: 4.10). No BTF needed. Tested: 6.8 (T480).

## Build
- Workspace member `ebpf/` (no_std, aya-ebpf), driven by `aya-build` from the root `build.rs` (nightly +
  `-Z build-std=core` + bpf-linker). Setup on a Linux box:
  `rustup toolchain install nightly -c rust-src` and the bpf-linker release tarball into ~/.local/bin.
- macOS build unchanged; `build.rs` is a no-op there.
- cargo-dist: `github-build-setup = build-setup.yml` installs nightly + bpf-linker on the Linux runners.
- CI (`.github/workflows/ci.yml`): Linux builds from source, clippy, tests, unprivileged fallback check, then
  `sudo sh scripts/ebpf-smoke.sh` for real rates (GitHub runners have passwordless sudo); macOS build + tests.

## UI
- No new columns. Footer hint when rates are unavailable. `?` help gets a line about Linux privileges.
- Optional, cheap: an "eBPF" badge in the header on Linux when the probe is live.

## Testing, on the T480 (zoro: Ubuntu 24.04, kernel 6.8, BTF present, bpftool installed)
1. Unit: 4-tuple key encoding v4/v6, map join with /proc rows.
2. Live: `sudo whotop` while `curl -o /dev/null https://speed.hetzner.de/100MB.bin` runs: the curl row must show ↓/s
   within one tick and total ≈ 100 MB at the end. Same with `iperf3` for ↑/s, and `dig` for UDP.
3. Negative: run without root, expect the fallback line, not a crash.
4. CI: ubuntu-latest builds both crates and runs the unit tests; kprobe attach can't run in CI (no privileges).

## Steps and estimate
1. Day 1: workspace + xtask + empty probe that attaches and prints map size. (toolchain risk front-loaded)
2. Day 2: tcp send/recv probes + map + join; rates visible for TCP.
3. Day 3: UDP probes; LRU map; fallback path + footer hint + setcap script.
4. Day 4: kernel matrix check, README, docs site page, asciinema of live rates, release v0.2.0.
Roughly one week of evenings. The reviewer offered 2 to 3 months; reply with the recording when v0.2.0 is out.

## Not doing in v0.2
- Per-packet capture (pcap) or DNS sniffing; the "what" column stays port/hostname based.
- Windows.
