//! Adding a printer: what CUPS finds (`lpinfo -l -v`), which driver suits it, and the queue's
//! name. Network and IPP-over-USB printers need no driver ("driverless", IPP Everywhere); older
//! ones get the first matching driver CUPS has (`lpinfo -m`).

/// A printer CUPS found.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub uri: String,
    /// "network", "direct" (USB), "file" (the PDF printer) or "serial".
    pub class: String,
    pub info: String,
    pub model: String,
    pub device_id: String,
}

/// Whether a discovered or typed printer URI uses an allowed CUPS scheme and contains no
/// control characters, whitespace, or leading dash that could be read as a flag.
pub fn valid_device_uri(uri: &str) -> bool {
    const SCHEMES: [&str; 14] = [
        "ipp://", "ipps://", "dnssd://", "implicitclass://", "usb://", "socket://", "lpd://",
        "http://", "https://", "cups-pdf:/", "hp:/", "hpfax:/", "parallel:/", "serial:/",
    ];
    !uri.is_empty()
        && uri.len() <= 512
        && !uri.starts_with('-')
        && !uri.chars().any(|c| c.is_whitespace() || c.is_control())
        && SCHEMES.iter().any(|s| uri.starts_with(s))
}

/// Whether a CUPS driver name (`everywhere` or PPD path from `lpinfo -m`) is safe to pass to `lpadmin -m`.
pub fn valid_driver(driver: &str) -> bool {
    !driver.is_empty()
        && driver.len() <= 256
        && !driver.starts_with('-')
        && !driver.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether a CUPS queue name is safe to pass to `lpadmin` / `lpoptions` / `lp`.
pub fn valid_queue_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 127
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// `lpinfo -l -v`, less the bare scheme lines ("ipp", "socket"...) that only say what kinds of
/// address could be typed in.
pub fn parse_devices(text: &str) -> Vec<Device> {
    let mut all = Vec::new();
    let mut current: Option<Device> = None;
    for line in text.lines() {
        if let Some(uri) = line.strip_prefix("Device: uri = ") {
            all.extend(current.take());
            current = Some(Device { uri: uri.trim().to_string(), ..Device::default() });
        } else if let (Some(device), Some((key, value))) = (current.as_mut(), line.trim().split_once(" = ")) {
            let value = value.trim().to_string();
            match key {
                "class" => device.class = value,
                "info" => device.info = value,
                "make-and-model" => device.model = value,
                "device-id" => device.device_id = value,
                _ => {}
            }
        }
    }
    all.extend(current);
    all.retain(|d| valid_device_uri(&d.uri));
    all
}

/// Whether the printer speaks IPP itself and needs no driver.
pub fn driverless(uri: &str) -> bool {
    ["ipp://", "ipps://", "dnssd://", "implicitclass://"].iter().any(|s| uri.starts_with(s))
        && !uri.contains("/cups") // a queue shared by another computer's CUPS is not a printer
        || uri.contains("._ipp._tcp") || uri.contains("._ipps._tcp")
}

/// A field of an IEEE 1284 device id ("MFG:HP;MDL:LaserJet 1020;...").
fn id_field<'a>(device_id: &'a str, keys: &[&str]) -> Option<&'a str> {
    device_id.split(';').find_map(|part| {
        let (key, value) = part.split_once(':')?;
        keys.iter().any(|k| key.trim().eq_ignore_ascii_case(k)).then(|| value.trim()).filter(|v| !v.is_empty())
    })
}

/// The driver for `device`: "everywhere" for IPP printers, else the first of CUPS's drivers
/// (`lpinfo -m`: "NAME DESCRIPTION" lines) whose description names the model.
pub fn driver_for(device: &Device, drivers: &str) -> Option<String> {
    if driverless(&device.uri) {
        return Some("everywhere".into());
    }
    let model = id_field(&device.device_id, &["MDL", "MODEL"]).map(str::to_string).or_else(|| {
        (!device.model.is_empty() && device.model != "Unknown").then(|| device.model.clone())
    })?;
    let model = model.to_lowercase();
    drivers
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(_, description)| description.to_lowercase().contains(&model))
        .map(|(name, _)| name.to_string())
}

/// A CUPS queue name from what the printer is called: letters, digits, - and _.
pub fn queue_name(text: &str) -> String {
    let mut name: String = text
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    name.truncate(100);
    if name.is_empty() {
        "Printer".into()
    } else {
        name
    }
}

/// What was typed as a printer's address, as a URI: a host name or IP address becomes its IPP
/// Everywhere address; full addresses of the usual kinds are kept.
pub fn address_uri(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > 300 || typed.contains(char::is_whitespace) {
        return None;
    }
    if typed.contains("://") {
        let known = ["ipp://", "ipps://", "http://", "https://", "socket://", "lpd://"];
        return known.iter().any(|k| typed.starts_with(k)).then(|| typed.to_string());
    }
    let host_chars = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    typed.chars().all(host_chars).then(|| format!("ipp://{typed}/ipp/print"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LPINFO: &str = "Device: uri = cups-pdf:/
        class = file
        info = CUPS-PDF
        make-and-model = Virtual PDF Printer
        device-id = MFG:Generic;MDL:CUPS-PDF Printer;DES:Generic CUPS-PDF Printer;CLS:PRINTER;
        location = 
Device: uri = ipp
        class = network
        info = Internet Printing Protocol (ipp)
        make-and-model = Unknown
        device-id = 
Device: uri = dnssd://Brother%20HL-L2350DW._ipp._tcp.local/?uuid=e3248000
        class = network
        info = Brother HL-L2350DW
        make-and-model = Brother HL-L2350DW series
        device-id = MFG:Brother;MDL:HL-L2350DW series;
";

    const DRIVERS: &str = "lsb/usr/cupsfilters/Generic-PDF_Printer-PDF.ppd Generic PDF Printer
CUPS-PDF_noopt.ppd Generic CUPS-PDF Printer (no options)
drv:///cupsfilters.drv/pwgrast.ppd Generic IPP Everywhere Printer";

    #[test]
    fn found_printers_without_the_bare_schemes() {
        let found = parse_devices(LPINFO);
        assert_eq!(found.iter().map(|d| d.info.as_str()).collect::<Vec<_>>(), ["CUPS-PDF", "Brother HL-L2350DW"]);
        assert_eq!(found[0].class, "file");
    }

    #[test]
    fn drivers() {
        let found = parse_devices(LPINFO);
        assert_eq!(driver_for(&found[0], DRIVERS).as_deref(), Some("CUPS-PDF_noopt.ppd"));
        assert_eq!(driver_for(&found[1], DRIVERS).as_deref(), Some("everywhere"));
        let unknown = Device { uri: "usb://Old/Thing".into(), device_id: "MFG:Old;MDL:Thing 9;".into(), ..Device::default() };
        assert_eq!(driver_for(&unknown, DRIVERS), None);
    }

    #[test]
    fn names_and_addresses() {
        assert_eq!(queue_name("Brother HL-L2350DW series"), "Brother_HL-L2350DW_series");
        assert_eq!(queue_name("  /// "), "Printer");
        assert_eq!(address_uri("192.168.1.20").as_deref(), Some("ipp://192.168.1.20/ipp/print"));
        assert_eq!(address_uri("printer.local").as_deref(), Some("ipp://printer.local/ipp/print"));
        assert_eq!(address_uri("socket://10.0.0.5:9100").as_deref(), Some("socket://10.0.0.5:9100"));
        assert_eq!(address_uri("file:///etc/shadow"), None);
        assert_eq!(address_uri("a b"), None);
        assert_eq!(address_uri("host;rm"), None);
        assert!(!valid_device_uri("file:///etc/shadow"));
        assert!(!valid_device_uri("-o/etc/shadow"));
        assert!(valid_device_uri("ipp://192.168.1.20/ipp/print"));
        assert!(valid_driver("everywhere"));
        assert!(!valid_driver("-p/evil"));
        assert!(valid_queue_name("Brother_HL-L2350DW"));
        assert!(!valid_queue_name("-x"));
    }
}
