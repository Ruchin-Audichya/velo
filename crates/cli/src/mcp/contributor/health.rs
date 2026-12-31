//! Only a read-only handshake and DoctorCheck may cross this boundary.
//! Never forward raw IPC errors, paths or debug strings to an MCP client.
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::json;
use velo_ipc::IpcClient;
use velo_wire::{CURRENT_PROTOCOL_VERSION, ClientRequest, DaemonResponse, DoctorDto};

use super::{Result, ServeOptions};

pub(super) struct Probe {
    options: ServeOptions,
    pending: Option<Receiver<Result>>,
}

impl Probe {
    pub(super) fn new(options: &ServeOptions) -> Self {
        Self {
            options: options.clone(),
            pending: None,
        }
    }

    pub(super) fn read(&mut self, name: &str) -> Result {
        // A blocked synchronous IPC read must not accumulate workers. Discard
        // late results rather than attributing them to the next request.
        if let Some(rx) = &self.pending
            && matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty))
        {
            return Err("probe_busy");
        }
        let options = self.options.clone();
        let tool = name.to_owned();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(check(&options, &tool));
            })
            .map_err(|_| "probe_unavailable")?;
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("probe_unavailable"),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.pending = Some(rx);
                Err("probe_timeout")
            }
        }
    }
}

fn check(options: &ServeOptions, name: &str) -> Result {
    let mut client = match &options.socket {
        Some(path) => IpcClient::connect_at(path.as_ref()),
        None => IpcClient::connect(),
    }
    .map_err(|_| "daemon_unavailable")?;
    let hello = ClientRequest::Hello {
        protocol: CURRENT_PROTOCOL_VERSION,
        client_name: "velo-mcp-developer".into(),
        local_account: options.local_account,
        account_selection: true,
        read_only: true,
        session_events: false,
    };
    match client.request(hello) {
        Ok(DaemonResponse::AccountSelected { local_account })
            if options.local_account.is_none_or(|id| id == local_account) => {}
        _ => return Err("handshake_failed"),
    }
    if name == "get_ipc_health" {
        return Ok(json!({"handshake":"ok","read_only":true}));
    }
    match client.request(ClientRequest::DoctorCheck) {
        Ok(DaemonResponse::Doctor(dto)) => summarize(name, &dto),
        _ => Err("doctor_unavailable"),
    }
}

fn summarize(name: &str, dto: &DoctorDto) -> Result {
    // The daemon formats ConnectionState with Debug. Pairing includes
    // credentials and disconnect reasons can contain personal information.
    let state = match dto.connection_state.split_whitespace().next() {
        Some("Connected") => "connected",
        Some("Connecting") => "connecting",
        Some("Pairing") => "pairing",
        Some("Syncing") => "syncing",
        Some("Disconnected") => "disconnected",
        Some("LoggedOut") => "logged_out",
        _ => "unknown",
    };
    match name {
        "get_connection_health" => Ok(json!({"state":state,"daemon_running":dto.daemon_running})),
        "get_sync_diagnostics" => {
            let replay = match state {
                "unknown" => None,
                _ => Some(state == "syncing"),
            };
            Ok(json!({"state":state,"history_replay":replay}))
        }
        "get_media_cache_stats" => Ok(json!({"scope":"shared","bytes":dto.media_cache_bytes})),
        _ => Err("unsupported_tool"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_secrets_and_paths_never_reach_the_client() {
        let dto = DoctorDto {
            connection_state: "Pairing { qr: SECRET }".into(),
            socket_path: "SECRET".into(),
            media_cache_dir: "SECRET".into(),
            ..Default::default()
        };
        for tool in [
            "get_connection_health",
            "get_sync_diagnostics",
            "get_media_cache_stats",
        ] {
            assert!(
                !summarize(tool, &dto)
                    .unwrap()
                    .to_string()
                    .contains("SECRET")
            );
        }
    }
}
