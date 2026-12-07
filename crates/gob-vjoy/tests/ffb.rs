//! A game's force feedback report to an acquired vJoy device completes (it is read and dropped).
//! Needs vJoy with force feedback on device 1 and no program holding it; acquires device 1 for
//! a moment (it is reset on release): `cargo test -p gob-vjoy --test ffb -- --ignored`.
//! `an_acquired_device_sends_and_releases_at_once` needs no force feedback.
#![cfg(windows)]

use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid,
    HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::PCWSTR;

/// PID Device Control report of vJoy device 1 (`HID_ID_CTRLREP + 0x10`).
const DEVICE_CONTROL_1: u8 = 0x1C;
/// Device Control: continue all effects.
const CONTINUE: u8 = 6;

/// Paths of vJoy's HID collections (`HID\HIDCLASS&Col01` and on), as gob-vjoy finds them.
fn vjoy_collections() -> Vec<String> {
    let mut paths = Vec::new();
    // SAFETY: SetupAPI enumeration with buffers sized by the first call.
    unsafe {
        let class = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&class),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return paths;
        };
        for i in 0.. {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &class, i, &mut data).is_err() {
                break;
            }
            let mut needed = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut needed), None);
            let mut buffer = vec![0u8; needed as usize + 8];
            let detail = buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), needed, None, None)
                .is_err()
            {
                continue;
            }
            let path = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(path, len));
            let lower = path.to_ascii_lowercase();
            if lower.contains("vid_1234&pid_bead") || lower.contains("hidclass") {
                paths.push(path);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    paths
}

fn open(path: &str) -> Option<HANDLE> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: CreateFileW on a NUL-terminated path.
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .ok()
    }
}

fn output_len(handle: HANDLE) -> u16 {
    let mut data = PHIDP_PREPARSED_DATA::default();
    let mut caps = HIDP_CAPS::default();
    // SAFETY: capability query on an open HID handle; the preparsed data is freed.
    unsafe {
        if !HidD_GetPreparsedData(handle, &mut data) {
            return 0;
        }
        let _ = HidP_GetCaps(data, &mut caps);
        let _ = HidD_FreePreparsedData(data);
    }
    caps.OutputReportByteLength
}

/// The collection is vJoy's (vendor 1234, product BEAD), not another root HID device.
fn is_vjoy(handle: HANDLE) -> bool {
    let mut attributes = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // SAFETY: attribute query on an open HID handle.
    let read = unsafe { HidD_GetAttributes(handle, &mut attributes) };
    read && attributes.VendorID == 0x1234 && attributes.ProductID == 0xBEAD
}

/// Writes a Device Control report to device 1's collection as a game would; whether it
/// completed within `wait`.
fn game_writes_device_control(wait: Duration) -> bool {
    let paths = vjoy_collections();
    let Some((handle, len)) = paths.iter().find_map(|p| {
        if !p.to_ascii_lowercase().contains("&col01") {
            return None;
        }
        let h = open(p)?;
        if !is_vjoy(h) {
            // SAFETY: opened above, used by nothing else.
            unsafe {
                let _ = CloseHandle(h);
            }
            return None;
        }
        Some((h, output_len(h)))
    }) else {
        panic!("vJoy device 1 not found among {paths:?}");
    };
    assert!(
        len > 1,
        "device 1 has no force feedback reports ({len}, {paths:?}): turn force feedback on"
    );
    let mut report = vec![0u8; usize::from(len)];
    report[0] = DEVICE_CONTROL_1;
    report[1] = CONTINUE;
    // SAFETY: the report and OVERLAPPED stay in place until the write completes or is
    // cancelled and waited for.
    unsafe {
        let event = CreateEventW(None, true, false, None).unwrap();
        let mut overlapped = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let done = match WriteFile(handle, Some(&report), None, Some(&mut overlapped)) {
            Ok(()) => true,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                WaitForSingleObject(event, wait.as_millis() as u32).0 == 0
            }
            Err(e) => panic!("write: {e}"),
        };
        if !done {
            let _ = CancelIoEx(handle, Some(&overlapped));
        }
        let mut n = 0;
        let _ = GetOverlappedResult(handle, &overlapped, &mut n, true);
        let _ = CloseHandle(event);
        let _ = CloseHandle(handle);
        done
    }
}

#[test]
#[ignore]
fn a_game_force_feedback_report_completes_while_the_device_is_acquired() {
    let vjoy = gob_vjoy::VJoy::load().expect("vJoy");
    let device = vjoy.acquire(1).expect("vJoy device 1 free");
    for _ in 0..3 {
        assert!(
            game_writes_device_control(Duration::from_secs(2)),
            "the report waits for the program holding the device"
        );
    }
    drop(device);
    // Released: the driver takes reports itself again.
    assert!(game_writes_device_control(Duration::from_secs(2)));
}

/// The device works and lets go at once with the force feedback reader running.
#[test]
#[ignore]
fn an_acquired_device_sends_and_releases_at_once() {
    let vjoy = gob_vjoy::VJoy::load().expect("vJoy");
    let device = vjoy.acquire(1).expect("vJoy device 1 free");
    assert!(device.set_axis(1, 0.5) && device.set_button(1, true));
    assert!(device.set_button(1, false) && device.reset());
    let start = std::time::Instant::now();
    drop(device);
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(vjoy.status(1), gob_vjoy::Status::Free);
}
