# whotop

Who is your computer talking to?

A terminal monitor in the spirit of btop, except the main panel is not CPU.
It is every network socket on the machine: which program owns it, who is on
the other end (as a company or hostname, not just an IP), what the port is
normally used for, and how many bytes are moving right now. Select a row and
the side panel explains it in plain English.

Built for people who open Activity Monitor or `lsof -i`, see a wall of IP
addresses, and wonder what any of it means.

## Status

Works on macOS and Linux. On Linux, per-connection rates come from a small
eBPF program and need root (`sudo whotop`); without root you still get the
connection list, just no bytes.

## Install

macOS or Linux, one line:

```sh
curl -fsSL https://github.com/ivedmohan/whotop/releases/latest/download/whotop-installer.sh | sh
```

That downloads the right prebuilt binary for your OS and CPU, checks its
checksum, and puts it in `~/.local/bin`. Then run `whotop`.

Other ways:

```sh
brew install ivedmohan/tap/whotop   # Homebrew (macOS or Linux)
cargo install whotop                 # from crates.io, needs Rust
```

Or grab a binary from the [releases page](https://github.com/ivedmohan/whotop/releases)
(Apple Silicon, Intel Mac, Linux x86_64, Linux arm64).

Options: `--interval <seconds>` (default 1), `--no-hints`, `--once` (no TUI:
sample twice, print the table, exit; handy over SSH and in scripts).

## Docs

Full documentation is at **[whotop.gitbook.io/whotop-docs](https://whotop.gitbook.io/whotop-docs/)**:
installing, reading the screen, what every label means, how it works, and
troubleshooting. The source is in [`docs/`](docs/README.md).

## Keys

| key | action |
|---|---|
| `j` / `k`, arrows | move |
| `tab` | switch between connections and processes |
| `s` | sort: rate, total, process, newest |
| `/` | filter by process, host, company, port or protocol; `esc` clears |
| `l` | also show listening sockets |
| `i` | only sockets with traffic right now |
| `b` | beginner hints on / off |
| `?` | help |
| `q` | quit |

## How it works

- **macOS**: one `nettop -L 1` sample per tick. The kernel exposes per-socket
  byte counters to any user through the same mechanism Activity Monitor uses,
  so there is no sudo. Rates are the difference between two samples.
- **Linux**: `/proc/net/{tcp,udp}{,6}` joined to `/proc/<pid>/fd` for the
  owning process, which needs no privileges. Bytes come from two eBPF
  `cgroup_skb` programs (`ebpf/`) attached to the root cgroup, so every
  packet in or out of any process is counted per socket into a per-CPU LRU
  map; whotop reads the map each tick and joins it to the `/proc` rows by
  protocol and 4-tuple. Attaching needs `CAP_BPF` and `CAP_NET_ADMIN`, hence
  `sudo`. The program only reads stable `__sk_buff` fields, so there are no
  kernel headers or per-kernel builds; anything from 4.10 with cgroup v2
  works. Counts are IP-layer bytes (headers included), close to what
  `nettop` reports on macOS. Loopback traffic is seen on both sides.
  Building it needs nightly Rust and `bpf-linker`; `cargo install` and
  machines without them use the committed `bpf/whotop-ebpf.o` instead.
- CPU, memory and the process table come from `sysinfo`. The UI is `ratatui`.
- "Who" is a small hand-curated table of well-known IP ranges (Apple, Google,
  Cloudflare, GitHub, AWS, Meta, Microsoft, Fastly, Akamai and a few more),
  falling back to reverse DNS in a background thread, falling back to the IP.
- "What" is a table of well-known ports with a one-line explanation and
  whether the traffic is normally encrypted.

## License

MIT.
