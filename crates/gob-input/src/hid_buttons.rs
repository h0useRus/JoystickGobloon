//! Buttons a controller sends only in its raw HID input reports: bits its report descriptor
//! marks constant, so the system never reports them as buttons (e.g. a grip's mode switch).
//! Device plugins declare them; [`HidRule`]s carry them to the input thread, which adds them to
//! the buttons of the devices they fit where the platform reads raw reports
//! ([`crate::reads_hid_buttons`]).

/// One extra button: a bit field of an input report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidButton {
    /// Report id; 0 when the device uses none.
    pub report: u8,
    /// Byte in the report as read from the device, the report id first when it uses ids
    /// (as a dump of the raw device shows it).
    pub byte: u16,
    pub mask: u8,
    /// Pressed while `byte & mask == value`; `None`: while any bit of `mask` is set.
    pub value: Option<u8>,
    /// Button number, 1-based; above the device's own buttons.
    pub button: u16,
}

impl HidButton {
    /// Whether the button is down when its byte reads `byte`.
    pub fn pressed(&self, byte: u8) -> bool {
        match self.value {
            Some(v) => byte & self.mask == v,
            None => byte & self.mask != 0,
        }
    }

    /// Its state in `report` (as read, see [`Self::byte`]) of report id `id` (0 without ids);
    /// `None` when the report is another one or too short.
    pub fn read(&self, id: u8, report: &[u8]) -> Option<bool> {
        if id != self.report {
            return None;
        }
        report.get(usize::from(self.byte)).map(|&b| self.pressed(b))
    }
}

/// The controllers a device plugin fits and the extra buttons it declares (maybe none: a
/// plugin without any still wins over a weaker fitting one that has some).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidRule {
    pub vid: u16,
    pub pid: Option<u16>,
    /// A part of the product name, ignoring case.
    pub name: Option<String>,
    pub buttons: Vec<HidButton>,
}

/// How well a device fits a plugin's match (`vid`, optional `pid` and product name part):
/// `None` = not at all; more = closer. The vendor id alone is not enough.
pub fn match_score(
    vid: u16,
    pid: Option<u16>,
    name: Option<&str>,
    device: (u16, u16, &str),
) -> Option<u8> {
    let (device_vid, device_pid, device_name) = device;
    if vid != device_vid {
        return None;
    }
    let pid_fits = match pid {
        Some(p) if p != device_pid => return None,
        Some(_) => true,
        None => false,
    };
    let name_fits = match name {
        Some(part) if !device_name.to_lowercase().contains(&part.to_lowercase()) => return None,
        Some(_) => true,
        None => false,
    };
    if !pid_fits && !name_fits {
        return None;
    }
    Some(u8::from(pid_fits) * 2 + u8::from(name_fits))
}

/// The extra buttons of the rule a device fits best: the highest [`match_score`], then the
/// longest name part, then the last rule (as device plugins pick theirs).
pub fn buttons_for<'a>(rules: &'a [HidRule], vid: u16, pid: u16, name: &str) -> &'a [HidButton] {
    rules
        .iter()
        .filter_map(|r| {
            let score = match_score(r.vid, r.pid, r.name.as_deref(), (vid, pid, name))?;
            let named = r.name.as_ref().map_or(0, |n| n.trim().len());
            Some(((score, named), r))
        })
        .max_by_key(|(fit, _)| *fit)
        .map_or(&[], |(_, r)| &r.buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(button: u16) -> HidButton {
        HidButton {
            report: 1,
            byte: 63,
            mask: 0x02,
            value: None,
            button,
        }
    }

    #[test]
    fn reads_its_bit_of_its_report() {
        let b = mode(33);
        let mut report = [0u8; 64];
        report[0] = 1;
        assert_eq!(b.read(1, &report), Some(false));
        report[63] = 0x02;
        assert_eq!(b.read(1, &report), Some(true));
        assert_eq!(b.read(2, &report), None, "another report");
        assert_eq!(b.read(1, &report[..40]), None, "too short");
        let exact = HidButton {
            value: Some(0x01),
            mask: 0x03,
            ..mode(33)
        };
        assert!(exact.pressed(0x01));
        assert!(!exact.pressed(0x03));
    }

    #[test]
    fn best_fitting_rule_wins() {
        let rule = |pid, name: Option<&str>, buttons| HidRule {
            vid: 0x044F,
            pid,
            name: name.map(str::to_string),
            buttons,
        };
        let rules = [
            rule(None, Some("Stick"), vec![mode(40)]),
            rule(Some(0x0440), None, vec![mode(33)]),
            rule(None, Some("Other Stick P"), Vec::new()),
        ];
        assert_eq!(buttons_for(&rules, 0x044F, 0x0440, "A Stick")[0].button, 33);
        assert_eq!(buttons_for(&rules, 0x044F, 0x0441, "A Stick")[0].button, 40);
        assert!(
            buttons_for(&rules, 0x044F, 0x0441, "Other Stick P").is_empty(),
            "a longer name part wins, even without buttons"
        );
        assert!(buttons_for(&rules, 0x231D, 0x0440, "A Stick").is_empty());
    }
}
