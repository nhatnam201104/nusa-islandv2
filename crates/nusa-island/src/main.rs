//! Vòng đọc stdin tạm thời cho T1: bắt tay với extension qua pipe JSON.
//! T3 thay bằng main loop của GLib (đọc stdin không dùng thread).

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use nusa_island::protocol::{self, Inbound, LogLevel, Outbound, PROTO_VERSION};

fn respond(msg: &Inbound) -> Option<Outbound> {
    match msg {
        Inbound::Hello { proto, .. } if *proto == PROTO_VERSION => Some(Outbound::Ready {
            proto: PROTO_VERSION,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }),
        Inbound::Hello { proto, .. } => Some(Outbound::Log {
            level: LogLevel::Error,
            msg: format!("unsupported protocol {proto}, expected {PROTO_VERSION}"),
        }),
        _ => None,
    }
}

fn main() -> ExitCode {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(e) => {
                eprintln!("nusa-island: stdin read failed: {e}");
                return ExitCode::FAILURE;
            }
        };
        let reply = match protocol::parse_line(&line) {
            Ok(msg) => respond(&msg),
            Err(e) => {
                eprintln!("nusa-island: ignoring line: {e}");
                None
            }
        };
        if let Some(reply) = reply {
            let written = out.write_all(protocol::encode_line(&reply).as_bytes());
            if let Err(e) = written.and_then(|()| out.flush()) {
                eprintln!("nusa-island: stdout write failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
