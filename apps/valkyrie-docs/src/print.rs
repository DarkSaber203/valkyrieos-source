//! CUPS printing helpers (`lpstat` printer discovery + `lp` option building).

use std::{path::Path, process::Command};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageRangeMode {
    #[default]
    All,
    Current,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TwoSided {
    #[default]
    OneSided,
    LongEdge,
    ShortEdge,
}

impl TwoSided {
    pub const ALL: [Self; 3] = [Self::OneSided, Self::LongEdge, Self::ShortEdge];

    pub fn label(self) -> &'static str {
        match self {
            Self::OneSided => "One-sided",
            Self::LongEdge => "Long edge",
            Self::ShortEdge => "Short edge",
        }
    }

    pub fn lp_option(self) -> &'static str {
        match self {
            Self::OneSided => "sides=one-sided",
            Self::LongEdge => "sides=two-sided-long-edge",
            Self::ShortEdge => "sides=two-sided-short-edge",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintOrientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

impl PrintOrientation {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Portrait, Self::Landscape];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PrintDialogState {
    pub printers: Vec<String>,
    pub printer_idx: usize,
    pub range_mode: PageRangeMode,
    pub custom_range: String,
    pub current_page: usize,
    pub total_pages: usize,
    pub copies: u32,
    pub two_sided: TwoSided,
    pub orientation: PrintOrientation,
    pub error: Option<String>,
}

impl PrintDialogState {
    pub fn open(current_page: usize, total_pages: usize) -> Self {
        let (printers, default_name) = discover_printers();
        let printer_idx = default_name
            .as_deref()
            .and_then(|d| printers.iter().position(|p| p == d))
            .unwrap_or(0);
        Self {
            printers,
            printer_idx,
            range_mode: PageRangeMode::All,
            custom_range: String::new(),
            current_page,
            total_pages,
            copies: 1,
            two_sided: TwoSided::OneSided,
            orientation: PrintOrientation::Auto,
            error: None,
        }
    }

    pub fn selected_printer(&self) -> Option<&str> {
        self.printers.get(self.printer_idx).map(String::as_str)
    }
}

/// Parses `lpstat -p -d` output into `(printers, default_printer)`.
pub fn parse_lpstat(text: &str) -> (Vec<String>, Option<String>) {
    let mut printers = Vec::new();
    let mut default = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("printer ") {
            if let Some(name) = rest.split_whitespace().next() {
                if !name.is_empty() && !name.starts_with('-') && !printers.iter().any(|p| p == name) {
                    printers.push(name.to_string());
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("system default destination:") {
            let name = rest.trim();
            if !name.is_empty() && !name.starts_with('-') {
                default = Some(name.to_string());
            }
        }
    }
    (printers, default)
}

pub fn discover_printers() -> (Vec<String>, Option<String>) {
    let Ok(out) = Command::new("lpstat").args(["-p", "-d"]).output() else {
        return (Vec::new(), None);
    };
    parse_lpstat(&String::from_utf8_lossy(&out.stdout))
}

/// Validates a custom CUPS page range string like `"1-3, 5, 8-10"`.
pub fn clean_page_range(raw: &str, max_page: usize) -> Result<String, String> {
    let mut parts = Vec::new();
    for token in raw.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if let Some((a, b)) = token.split_once('-') {
            let start: usize = a.trim().parse().map_err(|_| format!("Invalid page range: {token}"))?;
            let end: usize = b.trim().parse().map_err(|_| format!("Invalid page range: {token}"))?;
            if start == 0 || end < start || (max_page > 0 && end > max_page) {
                return Err(format!("Page range {token} is out of 1–{max_page}."));
            }
            parts.push(format!("{start}-{end}"));
        } else {
            let p: usize = token.parse().map_err(|_| format!("Invalid page number: {token}"))?;
            if p == 0 || (max_page > 0 && p > max_page) {
                return Err(format!("Page {p} is out of 1–{max_page}."));
            }
            parts.push(p.to_string());
        }
    }
    if parts.is_empty() {
        return Err("Enter pages such as 1-3, 5.".into());
    }
    Ok(parts.join(","))
}

pub fn build_lp_args(dlg: &PrintDialogState, path: &Path) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    if let Some(printer) = dlg.selected_printer() {
        if !printer.starts_with('-') && !printer.chars().any(char::is_control) {
            args.push("-d".into());
            args.push(printer.into());
        }
    }
    let copies = dlg.copies.clamp(1, 99);
    if copies > 1 {
        args.push("-n".into());
        args.push(copies.to_string());
    }
    match dlg.range_mode {
        PageRangeMode::All => {}
        PageRangeMode::Current => {
            args.push("-P".into());
            args.push((dlg.current_page + 1).to_string());
        }
        PageRangeMode::Custom => {
            let range = clean_page_range(&dlg.custom_range, dlg.total_pages)?;
            args.push("-P".into());
            args.push(range);
        }
    }
    if dlg.two_sided != TwoSided::OneSided {
        args.push("-o".into());
        args.push(dlg.two_sided.lp_option().into());
    }
    match dlg.orientation {
        PrintOrientation::Auto => {}
        PrintOrientation::Portrait => {
            args.push("-o".into());
            args.push("orientation-requested=3".into());
        }
        PrintOrientation::Landscape => {
            args.push("-o".into());
            args.push("orientation-requested=4".into());
        }
    }
    args.push("--".into());
    args.push(path.to_string_lossy().into_owned());
    Ok(args)
}

pub fn submit_print(dlg: &PrintDialogState, path: &Path) -> Result<(), String> {
    let args = build_lp_args(dlg, path)?;
    let out = Command::new("lp")
        .args(&args)
        .output()
        .map_err(|_| "Printing needs CUPS (the lp command).".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if why.contains("No default destination") {
            Err("There is no printer set up. Add one in Settings > Printers.".into())
        } else {
            Err(format!("Could not print: {why}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lpstat_printers_and_default() {
        let sample = "\
printer Brother_HL is idle.  enabled since Mon 12 Dec
printer Office_Color disabled since Tue 13 Dec
system default destination: Office_Color
";
        let (printers, def) = parse_lpstat(sample);
        assert_eq!(printers, vec!["Brother_HL", "Office_Color"]);
        assert_eq!(def.as_deref(), Some("Office_Color"));
    }

    #[test]
    fn validates_page_ranges_and_builds_lp_args() {
        assert_eq!(clean_page_range("1-3, 5, 8", 10).unwrap(), "1-3,5,8");
        assert!(clean_page_range("0-2", 10).is_err());
        assert!(clean_page_range("5-2", 10).is_err());
        assert!(clean_page_range("12", 10).is_err());

        let dlg = PrintDialogState {
            printers: vec!["Brother_HL".into()],
            printer_idx: 0,
            range_mode: PageRangeMode::Custom,
            custom_range: "2-4, 7".into(),
            current_page: 0,
            total_pages: 10,
            copies: 3,
            two_sided: TwoSided::LongEdge,
            orientation: PrintOrientation::Landscape,
            error: None,
        };
        let args = build_lp_args(&dlg, Path::new("/tmp/doc.pdf")).unwrap();
        assert_eq!(
            args,
            vec![
                "-d", "Brother_HL",
                "-n", "3",
                "-P", "2-4,7",
                "-o", "sides=two-sided-long-edge",
                "-o", "orientation-requested=4",
                "--", "/tmp/doc.pdf"
            ]
        );
    }
}
