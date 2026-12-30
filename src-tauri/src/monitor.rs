//! One long-lived subscription to the manager service, shared by the web view
//! (through `subscribe` channels) and the tray icon. It reconnects by itself
//! when the service restarts.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app_ipc::client::{ClientError, ManagerClient, ServerCheck};
use app_ipc::{Event, Request, Response, StatusReport, TunnelStats};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager as _};

use crate::error::AppError;

/// How this app introduces itself to the manager (logs only).
pub const CLIENT_NAME: &str = "desktop";
const RETRY: Duration = Duration::from_secs(2);

/// Opens a short-lived, authenticated connection to the manager.
pub async fn manager() -> Result<ManagerClient, ClientError> {
    ManagerClient::connect(CLIENT_NAME, ServerCheck::Service).await
}

/// What a web view channel receives. Mirrors `StreamEvent` in
/// `ui/src/backend/tauri.ts`: the manager's events, plus `service` when the
/// manager cannot be reached any more.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum StreamEvent {
    State(StatusReport),
    Stats(TunnelStats),
    Service(AppError),
}

impl From<Event> for StreamEvent {
    fn from(e: Event) -> Self {
        match e {
            Event::State(s) => Self::State(s),
            Event::Stats(t) => Self::Stats(t),
        }
    }
}

#[derive(Debug, Clone)]
enum Last {
    Unknown,
    Report(StatusReport),
    Unreachable(AppError),
}

pub struct Monitor {
    channels: Mutex<HashMap<u32, Channel<StreamEvent>>>,
    next_id: AtomicU32,
    last: Mutex<Last>,
    /// The service has reported its state since the app started.
    reported: AtomicBool,
}

impl std::fmt::Debug for Monitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Monitor").finish_non_exhaustive()
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            channels: Mutex::new(HashMap::new()),
            next_id: AtomicU32::new(1),
            last: Mutex::new(Last::Unknown),
            reported: AtomicBool::new(false),
        }
    }
}

impl Monitor {
    /// Registers a web view channel; it gets the last known state right away.
    pub fn add(&self, channel: Channel<StreamEvent>) -> u32 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let last = self.last.lock().map_or(Last::Unknown, |l| l.clone());
        match last {
            Last::Report(r) => {
                let _ = channel.send(StreamEvent::State(r));
            }
            Last::Unreachable(e) => {
                let _ = channel.send(StreamEvent::Service(e));
            }
            Last::Unknown => {}
        }
        if let Ok(mut channels) = self.channels.lock() {
            channels.insert(id, channel);
        }
        id
    }

    pub fn remove(&self, id: u32) {
        if let Ok(mut channels) = self.channels.lock() {
            channels.remove(&id);
        }
    }

    fn dispatch(&self, app: &AppHandle, event: &StreamEvent) {
        let next = match event {
            StreamEvent::State(r) => Some(Last::Report(r.clone())),
            StreamEvent::Service(e) => Some(Last::Unreachable(e.clone())),
            StreamEvent::Stats(_) => None,
        };
        if let Some(next) = next {
            let report = match &next {
                Last::Report(r) => Some(r),
                _ => None,
            };
            crate::tray::update(app, report);
            let before = self.last.lock().ok().and_then(|mut last| {
                let before = match &*last {
                    Last::Report(r) => Some(r.clone()),
                    _ => None,
                };
                *last = next.clone();
                before
            });
            if let Some(after) = report {
                let first = !self.reported.swap(true, Ordering::Relaxed);
                app.state::<Arc<crate::vpn::Vpn>>()
                    .on_state(before.as_ref(), after);
                crate::notify::on_state(app, before.as_ref(), after, first);
            }
        }
        // Send outside the lock: a send may wait on the web view.
        let targets: Vec<(u32, Channel<StreamEvent>)> = match self.channels.lock() {
            Ok(channels) => channels.iter().map(|(id, c)| (*id, c.clone())).collect(),
            Err(_) => return,
        };
        let closed: Vec<u32> = targets
            .into_iter()
            .filter(|(_, c)| c.send(event.clone()).is_err())
            .map(|(id, _)| id)
            .collect();
        // A closed web view (reload) fails to receive: forget it.
        if !closed.is_empty()
            && let Ok(mut channels) = self.channels.lock()
        {
            channels.retain(|id, _| !closed.contains(id));
        }
    }

    fn lost(&self, app: &AppHandle, error: ClientError) {
        let already = matches!(self.last.lock().as_deref(), Ok(Last::Unreachable(_)));
        if !already {
            tracing::info!("manager not reachable: {error}");
            self.dispatch(app, &StreamEvent::Service(error.into()));
        }
    }

    async fn follow(&self, app: &AppHandle) -> ClientError {
        let mut client = match manager().await {
            Ok(c) => c,
            Err(e) => return e,
        };
        let run = async {
            if let Response::Status(s) = client.request(Request::Status).await? {
                self.dispatch(app, &StreamEvent::State(s));
            }
            client.request(Request::Subscribe).await?;
            loop {
                let event = client.next_event().await?;
                self.dispatch(app, &event.into());
            }
        };
        let result: Result<std::convert::Infallible, ClientError> = run.await;
        match result {
            Err(e) => e,
        }
    }

    /// Runs forever: subscribe, forward events, reconnect after a failure.
    pub async fn run(&self, app: AppHandle) {
        loop {
            let e = self.follow(&app).await;
            self.lost(&app, e);
            tokio::time::sleep(RETRY).await;
        }
    }
}
