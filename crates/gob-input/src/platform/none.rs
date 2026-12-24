//! Platforms without controller access (neither Windows nor Linux): no controllers, no keyboard
//! keys, no mouse buttons.

use super::Buffered;
use crate::{Calibrations, DeviceState};

pub(crate) struct Platform;

/// Never exists: there is nothing to open.
pub(crate) enum NoDevice {}

impl super::Backend for Platform {
    type Found = ();
    type Device = NoDevice;

    fn new() -> Option<Self> {
        None
    }

    fn attached(&self) -> Vec<(String, ())> {
        Vec::new()
    }

    fn open(&self, _: &(), _: bool, _: &[crate::HidRule]) -> Option<NoDevice> {
        None
    }

    fn wait(
        &self,
        _: &[NoDevice],
        _: bool,
        _: std::time::Duration,
        _: Option<std::time::Duration>,
    ) {
    }
}

impl super::Device for NoDevice {
    fn state(&self) -> &DeviceState {
        match *self {}
    }

    fn previous(&self) -> &DeviceState {
        match *self {}
    }

    fn set_calibrations(&mut self, _: &Calibrations) {
        match *self {}
    }

    fn read(&mut self, _: &mut dyn FnMut(Buffered)) -> bool {
        match *self {}
    }
}

pub(crate) fn joystick_ids(_vendor_id: u16, _product_id: u16) -> Vec<u32> {
    Vec::new()
}

pub(crate) mod keyboard {
    use std::sync::Arc;

    /// Reports (scan code, extended, pressed).
    pub type KeySink = Arc<dyn Fn(u16, bool, bool) + Send + Sync>;
    /// Reports (mouse button id, pressed).
    pub type MouseSink = Arc<dyn Fn(u8, bool) + Send + Sync>;

    pub const CAN_BLOCK: bool = false;

    pub struct Hook;

    pub fn start(_keys: KeySink, _mouse: MouseSink) -> Option<Hook> {
        None
    }

    pub fn block(_keys: &[(u16, bool)], _mouse: &[u8]) {}

    pub fn blocked_held() -> Vec<(u16, bool)> {
        Vec::new()
    }
}
