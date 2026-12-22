//! `devcli svc ...`: talks to the manager service like the UI will.

use std::net::IpAddr;
use std::time::Duration;

use app_core::ApiClient;
use app_core::conf::DnsChoice;
use app_ipc::client::{ManagerClient, ServerCheck};
use app_ipc::{
    ConnectOptions, ConnectRequest, Event, Request, Response, StatusReport, TunnelState,
};
use clap::{Args, Subcommand};

use crate::{BoxError, ServerChoice, select_server, token_from_env};

#[derive(Args)]
pub struct SvcArgs {
    /// Skip the check that the endpoint is served by the manager service.
    /// Only for a manager started with `<service exe> console`.
    #[arg(long, global = true)]
    unverified: bool,
    #[command(subcommand)]
    command: SvcCommand,
}

#[derive(Subcommand)]
enum SvcCommand {
    /// Show the connection state.
    Status,
    /// Connect to a server (needs `NORD_TOKEN`) and wait for the handshake.
    Connect {
        #[command(flatten)]
        choice: ServerChoice,
        /// Split routes instead of /0 (disables WireGuard's built-in kill switch).
        #[arg(long)]
        no_kill_switch: bool,
        /// Keep the local network reachable (DNS excepted).
        #[arg(long)]
        allow_lan: bool,
        /// Custom DNS server (repeat up to twice). Defaults to NordVPN DNS.
        #[arg(long = "dns")]
        dns: Vec<IpAddr>,
    },
    /// Disconnect and remove the tunnel.
    Disconnect,
    /// Print state changes and traffic statistics until Ctrl+C.
    Watch,
}

pub async fn run(api: &ApiClient, args: SvcArgs) -> Result<(), BoxError> {
    let check = if args.unverified {
        eprintln!("warning: the manager endpoint is not verified");
        ServerCheck::Unverified
    } else {
        ServerCheck::Service
    };
    let mut client = ManagerClient::connect("devcli", check).await?;
    match args.command {
        SvcCommand::Status => {
            if let Response::Status(s) = client.request(Request::Status).await? {
                print_status(&s);
            }
            Ok(())
        }
        SvcCommand::Disconnect => {
            client.request(Request::Disconnect).await?;
            println!("disconnected");
            Ok(())
        }
        SvcCommand::Watch => {
            client.request(Request::Subscribe).await?;
            loop {
                match client.next_event().await? {
                    Event::State(s) => print_status(&s),
                    Event::Stats(t) => {
                        let age = t.last_handshake_unix_ms.map_or_else(
                            || "never".to_owned(),
                            |h| format!("{}s ago", t.at_unix_ms.saturating_sub(h) / 1000),
                        );
                        println!(
                            "  rx {:>12} B   tx {:>12} B   handshake {age}",
                            t.rx_bytes, t.tx_bytes
                        );
                    }
                }
            }
        }
        SvcCommand::Connect {
            choice,
            no_kill_switch,
            allow_lan,
            dns,
        } => {
            let token = token_from_env()?;
            let server = select_server(api, &choice).await?;
            eprintln!(
                "# {} ({}), load {}%",
                server.hostname, server.name, server.load
            );
            let private_key = api.credentials(&token).await?;
            drop(token);
            client.request(Request::Subscribe).await?;
            let request = ConnectRequest {
                server_id: server.id,
                endpoint: server.station,
                peer_public_key: server.public_key,
                private_key,
                options: ConnectOptions {
                    kill_switch: !no_kill_switch,
                    allow_lan,
                    dns: if dns.is_empty() {
                        DnsChoice::Nord
                    } else {
                        DnsChoice::Custom(dns)
                    },
                },
            };
            client.request(Request::Connect(request)).await?;
            wait_until_settled(&mut client).await
        }
    }
}

async fn wait_until_settled(client: &mut ManagerClient) -> Result<(), BoxError> {
    let settle = async {
        // The first states may still be those of the previous connection.
        let mut started = false;
        loop {
            if let Event::State(s) = client.next_event().await? {
                started |= s.state == TunnelState::Connecting;
                if !started {
                    continue;
                }
                print_status(&s);
                match s.state {
                    TunnelState::Connected => return Ok(()),
                    TunnelState::Error => {
                        return Err(BoxError::from("connection failed"));
                    }
                    _ => {}
                }
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(60), settle)
        .await
        .map_err(|_| "no final state after 60 s")?
}

fn print_status(s: &StatusReport) {
    let server = s
        .server
        .as_ref()
        .map(|i| format!(" {} ({})", i.hostname, i.endpoint))
        .unwrap_or_default();
    println!(
        "{:?}{server}{}",
        s.state,
        if s.traffic_blocked {
            "  [kill switch]"
        } else {
            ""
        }
    );
    if let Some(c) = &s.conflict {
        println!("  conflict: {}", c.describe());
    }
    if let Some(e) = &s.error {
        println!("  error {:?}: {}", e.code, e.message);
    }
}
