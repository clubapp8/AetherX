//! Windows Filtering Platform kill switch.
//!
//! The filters are persistent: they stay after a crash, a forced kill or a reboot, and are removed
//! only by a deliberate stop or by `aether --cleanup`. Outbound connections are blocked except for
//! this program, loopback, the TUN interface, DHCP and IPv6 neighbor discovery.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
#[derive(Clone, Copy)]
struct DisplayData {
    name: *const u16,
    description: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ByteBlob {
    size: u32,
    data: *mut u8,
}

const NO_BLOB: ByteBlob = ByteBlob {
    size: 0,
    data: null_mut(),
};

#[repr(C)]
struct Provider {
    key: Guid,
    display: DisplayData,
    flags: u32,
    data: ByteBlob,
    service_name: *const u16,
}

#[repr(C)]
struct SubLayer {
    key: Guid,
    display: DisplayData,
    flags: u32,
    provider: *const Guid,
    data: ByteBlob,
    weight: u16,
}

/// `FWP_VALUE0` and `FWP_CONDITION_VALUE0`: a type tag and a pointer-sized union.
#[repr(C)]
#[derive(Clone, Copy)]
struct Value {
    kind: u32,
    value: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Condition {
    field: Guid,
    match_type: u32,
    value: Value,
}

#[repr(C)]
struct Action {
    kind: u32,
    filter_type: Guid,
}

#[repr(C)]
struct Filter {
    key: Guid,
    display: DisplayData,
    flags: u32,
    provider: *const Guid,
    provider_data: ByteBlob,
    layer: Guid,
    sublayer: Guid,
    weight: Value,
    num_conditions: u32,
    conditions: *const Condition,
    action: Action,
    context: [u64; 2],
    reserved: *const Guid,
    id: u64,
    effective_weight: Value,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Provider>() == 64);
    assert!(std::mem::size_of::<SubLayer>() == 72);
    assert!(std::mem::size_of::<Condition>() == 40);
    assert!(std::mem::size_of::<Filter>() == 200);
};

#[link(name = "fwpuclnt")]
extern "system" {
    fn FwpmEngineOpen0(
        server: *const u16,
        authn: u32,
        identity: *const c_void,
        session: *const c_void,
        engine: *mut *mut c_void,
    ) -> u32;
    fn FwpmEngineClose0(engine: *mut c_void) -> u32;
    fn FwpmTransactionBegin0(engine: *mut c_void, flags: u32) -> u32;
    fn FwpmTransactionCommit0(engine: *mut c_void) -> u32;
    fn FwpmTransactionAbort0(engine: *mut c_void) -> u32;
    fn FwpmProviderAdd0(engine: *mut c_void, provider: *const Provider, sd: *const c_void) -> u32;
    fn FwpmProviderDeleteByKey0(engine: *mut c_void, key: *const Guid) -> u32;
    fn FwpmSubLayerAdd0(engine: *mut c_void, sublayer: *const SubLayer, sd: *const c_void) -> u32;
    fn FwpmSubLayerDeleteByKey0(engine: *mut c_void, key: *const Guid) -> u32;
    fn FwpmFilterAdd0(
        engine: *mut c_void,
        filter: *const Filter,
        sd: *const c_void,
        id: *mut u64,
    ) -> u32;
    fn FwpmFilterDeleteByKey0(engine: *mut c_void, key: *const Guid) -> u32;
    fn FwpmGetAppIdFromFileName0(name: *const u16, app_id: *mut *mut ByteBlob) -> u32;
    fn FwpmFreeMemory0(pointer: *mut *mut c_void);
}

const fn ours(last: u8) -> Guid {
    Guid(
        0x7ae1_7c10,
        0x4b1e,
        0x4f6a,
        [0x9a, 0x51, 0xae, 0x74, 0xe2, 0x00, 0x00, last],
    )
}

const PROVIDER: Guid = ours(0xf0);
const SUBLAYER: Guid = ours(0xf1);
/// Filter keys are `ours(0..MAX_FILTERS)`, so removal needs no enumeration.
const MAX_FILTERS: u8 = 16;

const LAYERS: [Guid; 2] = [
    // ALE_AUTH_CONNECT_V4
    Guid(0xc38d57d1, 0x05a7, 0x4c33, [0x90, 0x4f, 0x7f, 0xbc, 0xee, 0xe6, 0x0e, 0x82]),
    // ALE_AUTH_CONNECT_V6
    Guid(0x4a72393b, 0x319f, 0x44bc, [0x84, 0xc3, 0xba, 0x54, 0xdc, 0xb3, 0xb6, 0xb4]),
];
const APP_ID: Guid = Guid(0xd78e1e87, 0x8644, 0x4ea5, [0x94, 0x37, 0xd8, 0x09, 0xec, 0xef, 0xc9, 0x71]);
const FLAGS: Guid = Guid(0x632ce23b, 0x5167, 0x435c, [0x86, 0xd7, 0xe9, 0x03, 0x68, 0x4a, 0xa8, 0x0c]);
const LOCAL_INTERFACE: Guid = Guid(0x4cd62a49, 0x59c3, 0x4969, [0xb7, 0xf3, 0xbd, 0xa5, 0xd3, 0x28, 0x90, 0xa4]);
const PROTOCOL: Guid = Guid(0x3971ef2b, 0x623e, 0x4f9a, [0x8c, 0xb1, 0x6e, 0x79, 0xb8, 0x06, 0xb9, 0xa7]);
const LOCAL_PORT: Guid = Guid(0x0c1ba1af, 0x5765, 0x453f, [0xaf, 0x22, 0xa8, 0xf7, 0x91, 0xac, 0x77, 0x5b]);
const REMOTE_PORT: Guid = Guid(0xc35a604d, 0xd22b, 0x4e1a, [0x91, 0xb4, 0x68, 0xf6, 0x74, 0xee, 0x67, 0x4b]);

const UINT8: u32 = 1;
const UINT16: u32 = 2;
const UINT32: u32 = 3;
const UINT64: u32 = 4;
const BYTE_BLOB: u32 = 12;
const EQUAL: u32 = 0;
const FLAGS_ALL_SET: u32 = 6;
const BLOCK: u32 = 0x1001;
const PERMIT: u32 = 0x1002;
const PERSISTENT: u32 = 1;
const LOOPBACK: usize = 1;

const NOT_FOUND: [u32; 4] = [0x8032_0003, 0x8032_0005, 0x8032_0007, 0x8032_0008];

fn check(what: &str, code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!("{what} failed: 0x{code:08x}")))
    }
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

struct Engine(*mut c_void);

impl Engine {
    fn open() -> io::Result<Self> {
        let mut handle = null_mut();
        // SAFETY: every pointer argument is null or a valid out pointer. 10 is RPC_C_AUTHN_WINNT.
        let code = unsafe { FwpmEngineOpen0(null(), 10, null(), null(), &mut handle) };
        check("FwpmEngineOpen0", code)?;
        Ok(Self(handle))
    }

    /// Runs `body` in one transaction, so the old filters stay until the new ones are in.
    fn transaction(&self, body: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        // SAFETY: the engine handle is open for the lifetime of `self`.
        check("FwpmTransactionBegin0", unsafe { FwpmTransactionBegin0(self.0, 0) })?;
        let result = body().and_then(|()| {
            // SAFETY: as above, with a transaction in progress.
            check("FwpmTransactionCommit0", unsafe { FwpmTransactionCommit0(self.0) })
        });
        if result.is_err() {
            // SAFETY: as above.
            unsafe { FwpmTransactionAbort0(self.0) };
        }
        result
    }

    fn delete_all(&self) -> io::Result<()> {
        let gone = |what: &str, code: u32| {
            if NOT_FOUND.contains(&code) {
                Ok(())
            } else {
                check(what, code)
            }
        };
        for index in 0..MAX_FILTERS {
            // SAFETY: open engine and a valid key.
            gone("FwpmFilterDeleteByKey0", unsafe {
                FwpmFilterDeleteByKey0(self.0, &ours(index))
            })?;
        }
        // SAFETY: as above.
        gone("FwpmSubLayerDeleteByKey0", unsafe {
            FwpmSubLayerDeleteByKey0(self.0, &SUBLAYER)
        })?;
        // SAFETY: as above.
        gone("FwpmProviderDeleteByKey0", unsafe {
            FwpmProviderDeleteByKey0(self.0, &PROVIDER)
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: the handle came from FwpmEngineOpen0 and is closed once.
        unsafe { FwpmEngineClose0(self.0) };
    }
}

struct AppId(*mut ByteBlob);

impl Drop for AppId {
    fn drop(&mut self) {
        let mut pointer = self.0.cast::<c_void>();
        // SAFETY: allocated by FwpmGetAppIdFromFileName0 and freed once.
        unsafe { FwpmFreeMemory0(&mut pointer) };
    }
}

fn condition(field: Guid, match_type: u32, kind: u32, value: usize) -> Condition {
    Condition {
        field,
        match_type,
        value: Value { kind, value },
    }
}

/// Installs (or replaces) the kill switch, letting `tun_luid` and this program through.
pub fn install(tun_luid: u64) -> io::Result<()> {
    let exe = wide(std::env::current_exe()?.as_os_str());
    let mut blob = null_mut();
    // SAFETY: `exe` is NUL terminated and `blob` is a valid out pointer.
    let code = unsafe { FwpmGetAppIdFromFileName0(exe.as_ptr(), &mut blob) };
    check("FwpmGetAppIdFromFileName0", code)?;
    let app = AppId(blob);
    let luid = tun_luid;

    let name = wide(std::ffi::OsStr::new("AetherX kill switch"));
    let display = DisplayData {
        name: name.as_ptr(),
        description: name.as_ptr(),
    };

    // Each entry: (action, weight, conditions, IPv6 only). Conditions on one field are OR'ed.
    let rules: [(u32, usize, Vec<Condition>, bool); 6] = [
        (PERMIT, 15, vec![condition(APP_ID, EQUAL, BYTE_BLOB, app.0 as usize)], false),
        (PERMIT, 14, vec![condition(FLAGS, FLAGS_ALL_SET, UINT32, LOOPBACK)], false),
        (
            PERMIT,
            13,
            vec![condition(LOCAL_INTERFACE, EQUAL, UINT64, std::ptr::addr_of!(luid) as usize)],
            false,
        ),
        // DHCP and DHCPv6, so the lease of the physical adapter can be renewed.
        (
            PERMIT,
            12,
            vec![
                condition(PROTOCOL, EQUAL, UINT8, 17),
                condition(REMOTE_PORT, EQUAL, UINT16, 67),
                condition(REMOTE_PORT, EQUAL, UINT16, 547),
            ],
            false,
        ),
        // ICMPv6 router solicitation and neighbor discovery (the local port is the ICMP type).
        (
            PERMIT,
            11,
            vec![
                condition(PROTOCOL, EQUAL, UINT8, 58),
                condition(LOCAL_PORT, EQUAL, UINT16, 133),
                condition(LOCAL_PORT, EQUAL, UINT16, 135),
                condition(LOCAL_PORT, EQUAL, UINT16, 136),
            ],
            true,
        ),
        (BLOCK, 0, Vec::new(), false),
    ];

    let engine = Engine::open()?;
    engine.transaction(|| {
        engine.delete_all()?;
        let provider = Provider {
            key: PROVIDER,
            display,
            flags: PERSISTENT,
            data: NO_BLOB,
            service_name: null(),
        };
        // SAFETY: open engine; the struct and the strings it points to outlive the call.
        check("FwpmProviderAdd0", unsafe {
            FwpmProviderAdd0(engine.0, &provider, null())
        })?;
        let sublayer = SubLayer {
            key: SUBLAYER,
            display,
            flags: PERSISTENT,
            provider: &PROVIDER,
            data: NO_BLOB,
            weight: u16::MAX,
        };
        // SAFETY: as above.
        check("FwpmSubLayerAdd0", unsafe {
            FwpmSubLayerAdd0(engine.0, &sublayer, null())
        })?;

        let mut index = 0u8;
        for (layer_index, layer) in LAYERS.iter().enumerate() {
            for (action, weight, conditions, v6_only) in &rules {
                if *v6_only && layer_index == 0 {
                    continue;
                }
                let filter = Filter {
                    key: ours(index),
                    display,
                    flags: PERSISTENT,
                    provider: &PROVIDER,
                    provider_data: NO_BLOB,
                    layer: *layer,
                    sublayer: SUBLAYER,
                    weight: Value {
                        kind: UINT8,
                        value: *weight,
                    },
                    num_conditions: conditions.len() as u32,
                    conditions: if conditions.is_empty() {
                        null()
                    } else {
                        conditions.as_ptr()
                    },
                    action: Action {
                        kind: *action,
                        filter_type: Guid(0, 0, 0, [0; 8]),
                    },
                    context: [0; 2],
                    reserved: null(),
                    id: 0,
                    effective_weight: Value { kind: 0, value: 0 },
                };
                // SAFETY: the filter, its conditions, `luid`, `app` and `name` outlive the call.
                check("FwpmFilterAdd0", unsafe {
                    FwpmFilterAdd0(engine.0, &filter, null(), null_mut())
                })?;
                index += 1;
            }
        }
        Ok(())
    })
}

/// Removes the kill switch. Succeeds when there is none.
pub fn remove() -> io::Result<()> {
    let engine = Engine::open()?;
    engine.transaction(|| engine.delete_all())
}

/// `remove`, logging a failure instead of returning it.
pub fn remove_logged() {
    if let Err(e) = remove() {
        log::warn!("[!] wfp: could not remove the kill switch ({e}); run `aether --cleanup` as administrator");
    }
}
