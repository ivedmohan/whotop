mod app;
mod collect;
mod explain;
mod ui;

use anyhow::Result;
use app::App;
use ratatui::crossterm::event::{self, Event};
use std::time::Duration;

const USAGE: &str = "whotop: who is your computer talking to?

Usage: whotop [--interval <seconds>] [--no-hints] [--once]

  --interval <s>   sampling interval, default 1
  --no-hints       start with beginner hints off (toggle with b)
  --once           no TUI: sample twice, print the connections table, exit
  --bpf-dump       Linux, root: print the raw eBPF map after 2 s (debugging)
  -h, --help       this text
";

fn main() -> Result<()> {
    let mut interval = 1.0f64;
    let mut hints = true;
    let mut once = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--interval" => {
                interval = args.next().and_then(|v| v.parse().ok()).unwrap_or(1.0);
            }
            "--no-hints" => hints = false,
            "--once" => once = true,
            #[cfg(target_os = "linux")]
            "--bpf-dump" => {
                println!("{}", collect::net::bpf_dump(Duration::from_secs(2))?);
                return Ok(());
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => {
                eprintln!("unknown argument: {other}\n{USAGE}");
                std::process::exit(2);
            }
        }
    }
    let interval = Duration::from_secs_f64(interval.clamp(0.25, 60.0));

    let rx = collect::spawn(interval);
    if once {
        return print_once(rx);
    }
    let mut app = App::new(hints);
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app, rx);
    ratatui::restore();
    result
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    rx: std::sync::mpsc::Receiver<collect::Snapshot>,
) -> Result<()> {
    loop {
        let mut got = false;
        while let Ok(snap) = rx.try_recv() {
            app.apply(snap);
            got = true;
        }
        if !got {
            app.resolver.drain();
        }
        terminal.draw(|f| ui::draw(f, app))?;
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(k) if k.is_press() => app.on_key(k),
                _ => {}
            }
        }
        if app.should_quit {
            return Ok(());
        }
    }
}

/// Text mode for scripts, tests and recordings: the second sample has rates.
fn print_once(rx: std::sync::mpsc::Receiver<collect::Snapshot>) -> Result<()> {
    let _first = rx.recv()?;
    let snap = rx.recv()?;
    if let Some(e) = &snap.net_error {
        println!("could not read sockets: {e}");
    }
    match &snap.traffic_note {
        Some(n) => println!("per-connection bytes: unavailable ({n})"),
        None => println!("per-connection bytes: {}", if cfg!(target_os = "linux") { "eBPF active" } else { "from nettop" }),
    }
    println!("{:<18} {:>7} {:<4} {:<24} {:<24} {:>10} {:>10} {:>10}", "process", "pid", "", "local", "remote", "down/s", "up/s", "total");
    let mut conns = snap.conns;
    conns.sort_by(|a, b| b.rate().partial_cmp(&a.rate()).unwrap_or(std::cmp::Ordering::Equal).then(b.total().cmp(&a.total())));
    for c in &conns {
        let ep = |ip: Option<std::net::IpAddr>, port: u16| match ip {
            Some(ip) => format!("{ip}:{port}"),
            None => format!("*:{port}"),
        };
        let dash = |v: String| if c.has_bytes { v } else { "-".to_string() };
        println!(
            "{:<18} {:>7} {:<4} {:<24} {:<24} {:>10} {:>10} {:>10}",
            c.proc_name.chars().take(18).collect::<String>(),
            c.pid,
            c.proto.label(),
            ep(c.local_ip, c.local_port),
            ep(c.remote_ip, c.remote_port),
            dash(explain::human_rate(c.rate_in)),
            dash(explain::human_rate(c.rate_out)),
            dash(explain::human_bytes(c.total())),
        );
    }
    println!("{} connections, sample took {} ms", conns.len(), snap.sample_ms);
    Ok(())
}
