//! Firewall guard of the manager (Windows Filtering Platform).
//!
//! WireGuard's own kill switch lives in a *dynamic* WFP session of the tunnel
//! process: it disappears when that process stops or crashes. The manager
//! therefore holds its own dynamic session, used:
//! - [`GuardMode::BlockAll`] during transitions and after a tunnel crash:
//!   everything is blocked except loopback, DHCP, this executable (API lookups
//!   of the manager) and UDP to the WireGuard endpoint of the chosen server
//!   (the tunnel handshake, sent by a kernel socket of WireGuardNT);
//! - [`GuardMode::Tunnel`] while connected with the kill switch: the same, plus
//!   all traffic of the tunnel adapter. WireGuard's own rules apply on top (DNS
//!   only to the configured servers); if the tunnel process dies, this session
//!   keeps blocking with no gap;
//! - [`GuardMode::BlockIpv6`] while connected without kill switch: NordLynx has
//!   no IPv6, so IPv6 must not leak outside the tunnel.
//!
//! Being dynamic, the session is removed by Windows if the manager dies: no
//! rule can be left behind (and nothing remains after uninstall).

use std::net::Ipv4Addr;
use std::sync::Mutex;

use tracing::warn;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::ConvertInterfaceAliasToLuid;
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FWP_ACTION_BLOCK, FWP_ACTION_PERMIT, FWP_ACTION_TYPE, FWP_BYTE_BLOB, FWP_BYTE_BLOB_TYPE,
    FWP_CONDITION_FLAG_IS_LOOPBACK, FWP_CONDITION_VALUE0, FWP_CONDITION_VALUE0_0, FWP_MATCH_EQUAL,
    FWP_MATCH_FLAGS_ALL_SET, FWP_UINT8, FWP_UINT16, FWP_UINT32, FWP_UINT64, FWP_VALUE0,
    FWP_VALUE0_0, FWPM_ACTION0, FWPM_ACTION0_0, FWPM_CONDITION_ALE_APP_ID, FWPM_CONDITION_FLAGS,
    FWPM_CONDITION_IP_LOCAL_INTERFACE, FWPM_CONDITION_IP_LOCAL_PORT, FWPM_CONDITION_IP_PROTOCOL,
    FWPM_CONDITION_IP_REMOTE_ADDRESS, FWPM_CONDITION_IP_REMOTE_PORT, FWPM_DISPLAY_DATA0,
    FWPM_FILTER_CONDITION0, FWPM_FILTER0, FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, FWPM_SESSION_FLAG_DYNAMIC, FWPM_SESSION0, FWPM_SUBLAYER0,
    FwpmEngineClose0, FwpmEngineOpen0, FwpmFilterAdd0, FwpmFreeMemory0, FwpmGetAppIdFromFileName0,
    FwpmSubLayerAdd0, FwpmTransactionAbort0, FwpmTransactionBegin0, FwpmTransactionCommit0,
};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};

use super::{paths, wide};
use crate::backend::{BackendError, GuardMode};

const RPC_C_AUTHN_WINNT: u32 = 10;
const IPPROTO_UDP: u8 = 17;
const WIREGUARD_PORT: u16 = app_core::conf::WIREGUARD_PORT;

/// An open dynamic WFP session holding our filters.
struct Session(HANDLE);

// The engine handle is only used under the guard's mutex.
unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: handle opened by FwpmEngineOpen0; closing a dynamic session
        // deletes all its objects.
        unsafe {
            FwpmEngineClose0(self.0);
        }
    }
}

#[derive(Default)]
pub struct Guard {
    current: Mutex<Option<Applied>>,
}

/// What the current session enforces.
struct Applied {
    mode: GuardMode,
    peer: Option<Ipv4Addr>,
    tunnel_luid: Option<u64>,
    _session: Session,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Guard")
    }
}

fn check(rc: u32, what: &str) -> Result<(), BackendError> {
    if rc == 0 {
        Ok(())
    } else {
        Err(BackendError::new(format!("{what} failed: 0x{rc:08x}")))
    }
}

impl Guard {
    /// Switches to `mode`. The new rules are committed before the old session
    /// is closed, so there is no unprotected gap when changing modes.
    pub fn apply(&self, mode: GuardMode, peer: Option<Ipv4Addr>) -> Result<(), BackendError> {
        let mut current = self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let blocking = matches!(mode, GuardMode::BlockAll | GuardMode::Tunnel);
        let peer = if blocking { peer } else { None };
        let tunnel_luid = if mode == GuardMode::Tunnel {
            let luid = tunnel_luid();
            if luid.is_none() {
                warn!("tunnel adapter not found: blocking its traffic too");
            }
            luid
        } else {
            None
        };
        let unchanged = match current.as_ref() {
            Some(a) => a.mode == mode && a.peer == peer && a.tunnel_luid == tunnel_luid,
            None => mode == GuardMode::Off,
        };
        if unchanged {
            return Ok(());
        }
        let next = match mode {
            GuardMode::Off => None,
            mode => Some(Applied {
                mode,
                peer,
                tunnel_luid,
                _session: open_session(mode, peer, tunnel_luid)?,
            }),
        };
        // Dropping the previous value closes its session.
        *current = next;
        Ok(())
    }
}

/// LUID of the tunnel adapter, which changes when the tunnel is restarted.
fn tunnel_luid() -> Option<u64> {
    let mut luid = NET_LUID_LH::default();
    // SAFETY: valid alias string and output pointer.
    let rc =
        unsafe { ConvertInterfaceAliasToLuid(&HSTRING::from(paths::TUNNEL_NAME), &raw mut luid) };
    // SAFETY: `Value` is the whole 64-bit LUID.
    (rc.is_ok()).then_some(unsafe { luid.Value })
}

/// Holds the memory that FWPM structures point into while they are added.
struct Builder {
    engine: HANDLE,
    sublayer: GUID,
    name: Vec<u16>,
    app_id: *mut FWP_BYTE_BLOB,
}

impl Drop for Builder {
    fn drop(&mut self) {
        if !self.app_id.is_null() {
            // SAFETY: allocated by FwpmGetAppIdFromFileName0.
            unsafe { FwpmFreeMemory0((&raw mut self.app_id).cast()) };
        }
    }
}

fn weight(w: u8) -> FWP_VALUE0 {
    FWP_VALUE0 {
        r#type: FWP_UINT8,
        Anonymous: FWP_VALUE0_0 { uint8: w },
    }
}

fn cond_u16(field: GUID, value: u16) -> FWPM_FILTER_CONDITION0 {
    FWPM_FILTER_CONDITION0 {
        fieldKey: field,
        matchType: FWP_MATCH_EQUAL,
        conditionValue: FWP_CONDITION_VALUE0 {
            r#type: FWP_UINT16,
            Anonymous: FWP_CONDITION_VALUE0_0 { uint16: value },
        },
    }
}

fn cond_proto(value: u8) -> FWPM_FILTER_CONDITION0 {
    FWPM_FILTER_CONDITION0 {
        fieldKey: FWPM_CONDITION_IP_PROTOCOL,
        matchType: FWP_MATCH_EQUAL,
        conditionValue: FWP_CONDITION_VALUE0 {
            r#type: FWP_UINT8,
            Anonymous: FWP_CONDITION_VALUE0_0 { uint8: value },
        },
    }
}

impl Builder {
    fn add(
        &self,
        layer: GUID,
        action: FWP_ACTION_TYPE,
        w: u8,
        conditions: &mut [FWPM_FILTER_CONDITION0],
    ) -> Result<(), BackendError> {
        let filter = FWPM_FILTER0 {
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(self.name.as_ptr().cast_mut()),
                description: PWSTR::null(),
            },
            layerKey: layer,
            subLayerKey: self.sublayer,
            weight: weight(w),
            numFilterConditions: u32::try_from(conditions.len()).unwrap_or(0),
            filterCondition: if conditions.is_empty() {
                std::ptr::null_mut()
            } else {
                conditions.as_mut_ptr()
            },
            action: FWPM_ACTION0 {
                r#type: action,
                Anonymous: FWPM_ACTION0_0::default(),
            },
            ..Default::default()
        };
        // SAFETY: every pointer in `filter` refers to memory alive for the call.
        check(
            unsafe { FwpmFilterAdd0(self.engine, &raw const filter, None, None) },
            "FwpmFilterAdd0",
        )
    }

    fn permit_app(&self, layer: GUID) -> Result<(), BackendError> {
        let mut c = [FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_ALE_APP_ID,
            matchType: FWP_MATCH_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_BYTE_BLOB_TYPE,
                Anonymous: FWP_CONDITION_VALUE0_0 {
                    byteBlob: self.app_id,
                },
            },
        }];
        self.add(layer, FWP_ACTION_PERMIT, 15, &mut c)
    }

    fn permit_loopback(&self, layer: GUID) -> Result<(), BackendError> {
        let mut c = [FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_FLAGS,
            matchType: FWP_MATCH_FLAGS_ALL_SET,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_UINT32,
                Anonymous: FWP_CONDITION_VALUE0_0 {
                    uint32: FWP_CONDITION_FLAG_IS_LOOPBACK,
                },
            },
        }];
        self.add(layer, FWP_ACTION_PERMIT, 14, &mut c)
    }

    fn permit_dhcp(&self, layer: GUID, local: u16, remote: u16) -> Result<(), BackendError> {
        let mut c = [
            cond_proto(IPPROTO_UDP),
            cond_u16(FWPM_CONDITION_IP_LOCAL_PORT, local),
            cond_u16(FWPM_CONDITION_IP_REMOTE_PORT, remote),
        ];
        self.add(layer, FWP_ACTION_PERMIT, 13, &mut c)
    }

    fn permit_peer(&self, peer: Ipv4Addr) -> Result<(), BackendError> {
        let mut c = [
            FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT32,
                    // Host byte order.
                    Anonymous: FWP_CONDITION_VALUE0_0 {
                        uint32: u32::from(peer),
                    },
                },
            },
            cond_proto(IPPROTO_UDP),
            cond_u16(FWPM_CONDITION_IP_REMOTE_PORT, WIREGUARD_PORT),
        ];
        self.add(
            FWPM_LAYER_ALE_AUTH_CONNECT_V4,
            FWP_ACTION_PERMIT,
            15,
            &mut c,
        )
    }

    fn permit_interface(&self, layer: GUID, luid: u64) -> Result<(), BackendError> {
        let mut luid = luid;
        let mut c = [FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_IP_LOCAL_INTERFACE,
            matchType: FWP_MATCH_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_UINT64,
                Anonymous: FWP_CONDITION_VALUE0_0 {
                    uint64: &raw mut luid,
                },
            },
        }];
        self.add(layer, FWP_ACTION_PERMIT, 12, &mut c)
    }

    fn block_all(&self, layer: GUID) -> Result<(), BackendError> {
        self.add(layer, FWP_ACTION_BLOCK, 0, &mut [])
    }
}

#[allow(clippy::too_many_lines)]
fn open_session(
    mode: GuardMode,
    peer: Option<Ipv4Addr>,
    tunnel_luid: Option<u64>,
) -> Result<Session, BackendError> {
    let session_name = wide(format!("{} guard", app_brand::NAME));
    let session = FWPM_SESSION0 {
        displayData: FWPM_DISPLAY_DATA0 {
            name: PWSTR(session_name.as_ptr().cast_mut()),
            description: PWSTR::null(),
        },
        flags: FWPM_SESSION_FLAG_DYNAMIC,
        ..Default::default()
    };
    let mut engine = HANDLE::default();
    // SAFETY: local engine, Windows authentication, session description alive.
    check(
        unsafe {
            FwpmEngineOpen0(
                PCWSTR::null(),
                RPC_C_AUTHN_WINNT,
                None,
                Some(&raw const session),
                &raw mut engine,
            )
        },
        "FwpmEngineOpen0",
    )?;
    let session_handle = Session(engine);

    let exe =
        std::env::current_exe().map_err(|e| BackendError::new(format!("current exe: {e}")))?;
    let exe_w = wide(&exe);
    let mut builder = Builder {
        engine,
        sublayer: GUID::new().map_err(|e| BackendError::new(format!("GUID: {e}")))?,
        name: wide(format!("{} guard", app_brand::NAME)),
        app_id: std::ptr::null_mut(),
    };
    // SAFETY: valid path; the blob is freed in Builder::drop.
    check(
        unsafe { FwpmGetAppIdFromFileName0(PCWSTR(exe_w.as_ptr()), &raw mut builder.app_id) },
        "FwpmGetAppIdFromFileName0",
    )?;

    // SAFETY: handle from FwpmEngineOpen0.
    check(
        unsafe { FwpmTransactionBegin0(engine, 0) },
        "FwpmTransactionBegin0",
    )?;
    let result = (|| {
        let sublayer = FWPM_SUBLAYER0 {
            subLayerKey: builder.sublayer,
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(builder.name.as_ptr().cast_mut()),
                description: PWSTR::null(),
            },
            weight: 0xFFFF,
            ..Default::default()
        };
        // SAFETY: sublayer description alive for the call.
        check(
            unsafe { FwpmSubLayerAdd0(engine, &raw const sublayer, None) },
            "FwpmSubLayerAdd0",
        )?;

        let v4 = [
            FWPM_LAYER_ALE_AUTH_CONNECT_V4,
            FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
        ];
        let v6 = [
            FWPM_LAYER_ALE_AUTH_CONNECT_V6,
            FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
        ];
        let blocking = matches!(mode, GuardMode::BlockAll | GuardMode::Tunnel);
        if blocking {
            if let Some(peer) = peer {
                builder.permit_peer(peer)?;
            }
            for layer in v4 {
                builder.permit_app(layer)?;
                builder.permit_loopback(layer)?;
                builder.permit_dhcp(layer, 68, 67)?;
                if let Some(luid) = tunnel_luid {
                    builder.permit_interface(layer, luid)?;
                }
                builder.block_all(layer)?;
            }
        }
        for layer in v6 {
            if blocking {
                builder.permit_app(layer)?;
                builder.permit_dhcp(layer, 546, 547)?;
                if let Some(luid) = tunnel_luid {
                    builder.permit_interface(layer, luid)?;
                }
            }
            builder.permit_loopback(layer)?;
            builder.block_all(layer)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            // SAFETY: open transaction on this engine.
            check(
                unsafe { FwpmTransactionCommit0(engine) },
                "FwpmTransactionCommit0",
            )?;
            drop(builder);
            Ok(session_handle)
        }
        Err(e) => {
            // SAFETY: open transaction on this engine.
            unsafe { FwpmTransactionAbort0(engine) };
            Err(e)
        }
    }
}
