//! The colour themes and accents, and the same colours written for programs that are not ours
//! (GTK 3 and 4, Qt through qt6ct, and KDE Frameworks through kdeglobals). No GTK here: the Qt
//! shell and lock screen use it.

use crate::config::Settings;

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub bg: &'static str,
    pub panel: &'static str,
    pub raised: &'static str,
    pub border: &'static str,
    pub text: &'static str,
    pub dim: &'static str,
}

/// "dark" uses the colours of the original ValkyrieOS Theme.qml.
pub const THEMES: [Theme; 4] = [
    Theme { id: "dark", name: "Dark", bg: "#0D0F14", panel: "#161A22", raised: "#222834", border: "#2E3440", text: "#ECEFF4", dim: "#A3B1C2" },
    Theme { id: "light", name: "Light", bg: "#ECEFF4", panel: "#E5E9F0", raised: "#D8DEE9", border: "#C3CCDA", text: "#2E3440", dim: "#4C566A" },
    Theme { id: "aurora", name: "Aurora", bg: "#0F1B22", panel: "#142630", raised: "#1D3440", border: "#2A4652", text: "#ECEFF4", dim: "#A9C6C6" },
    // For low vision: pure black and white, solid surfaces, thick outlines (see CONTRAST_CSS).
    Theme { id: "contrast", name: "High contrast", bg: "#000000", panel: "#000000", raised: "#1A1A1A", border: "#FFFFFF", text: "#FFFFFF", dim: "#E6E6E6" },
];


/// The accent used with the high contrast theme, whatever accent was chosen.
pub const CONTRAST_ACCENT: &str = "#FFE066";

pub const ACCENTS: [(&str, &str); 7] = [
    ("ice", "#88C0D0"),
    ("aurora", "#8FBCBB"),
    ("moss", "#A3BE8C"),
    ("amber", "#EBCB8B"),
    ("ember", "#D08770"),
    ("crimson", "#BF616A"),
    ("violet", "#B48EAD"),
];

pub fn theme(id: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(&THEMES[0])
}

pub fn accent(name: &str) -> &'static str {
    ACCENTS.iter().find(|a| a.0 == name).unwrap_or(&ACCENTS[0]).1
}

pub fn rgb(hex: &str) -> [u8; 3] {
    let n = |i: usize| u8::from_str_radix(hex.get(1 + i * 2..3 + i * 2).unwrap_or("00"), 16).unwrap_or(0);
    [n(0), n(1), n(2)]
}

/// `a` with `t` (0 to 1) of `b` mixed in, as #RRGGBB.
pub fn mix(a: &str, b: &str, t: f64) -> String {
    let (x, y) = (rgb(a), rgb(b));
    let part = |i: usize| (f64::from(x[i]) * (1.0 - t) + f64::from(y[i]) * t).round() as u8;
    format!("#{:02X}{:02X}{:02X}", part(0), part(1), part(2))
}

/// Qt writes colours with the see-through part first.
fn argb(hex: &str) -> String {
    format!("#ff{}", hex.trim_start_matches('#').to_lowercase())
}

/// KDE Frameworks (`kdeglobals`) writes colours as decimal `R,G,B` triplets.
fn rgb_csv(hex: &str) -> String {
    let [r, g, b] = rgb(hex);
    format!("{r},{g},{b}")
}

/// What goes on top of the accent colour: dark on the pastels, black on the high contrast yellow.
fn on_accent(theme: &Theme) -> &'static str {
    if theme.id == "contrast" { "#000000" } else { "#1B1F27" }
}

fn accent_for(settings: &Settings) -> &'static str {
    if settings.theme == "contrast" { CONTRAST_ACCENT } else { accent(&settings.accent) }
}

/// Colour names that GTK 3 themes (Adwaita) and libadwaita programs both read.
pub fn gtk_css(settings: &Settings) -> String {
    let t = theme(&settings.theme);
    let accent = accent_for(settings);
    let on = on_accent(t);
    let light = t.id == "light";
    let accent_text = if light { mix(accent, t.text, 0.55) } else { accent.to_string() };
    let colours = [
        // GTK 3
        ("theme_bg_color", t.bg.to_string()),
        ("theme_fg_color", t.text.to_string()),
        ("theme_base_color", t.panel.to_string()),
        ("theme_text_color", t.text.to_string()),
        ("theme_selected_bg_color", accent.to_string()),
        ("theme_selected_fg_color", on.to_string()),
        ("theme_unfocused_bg_color", t.bg.to_string()),
        ("theme_unfocused_fg_color", t.text.to_string()),
        ("theme_unfocused_base_color", t.panel.to_string()),
        ("theme_unfocused_text_color", t.text.to_string()),
        ("theme_unfocused_selected_bg_color", accent.to_string()),
        ("theme_unfocused_selected_fg_color", on.to_string()),
        ("insensitive_bg_color", t.raised.to_string()),
        ("insensitive_fg_color", t.dim.to_string()),
        ("borders", t.border.to_string()),
        ("unfocused_borders", t.border.to_string()),
        ("content_view_bg", t.panel.to_string()),
        // libadwaita
        ("accent_bg_color", accent.to_string()),
        ("accent_fg_color", on.to_string()),
        ("accent_color", accent_text),
        ("window_bg_color", t.bg.to_string()),
        ("window_fg_color", t.text.to_string()),
        ("view_bg_color", t.panel.to_string()),
        ("view_fg_color", t.text.to_string()),
        ("headerbar_bg_color", t.panel.to_string()),
        ("headerbar_fg_color", t.text.to_string()),
        ("headerbar_border_color", t.border.to_string()),
        ("card_bg_color", t.raised.to_string()),
        ("card_fg_color", t.text.to_string()),
        ("dialog_bg_color", t.panel.to_string()),
        ("dialog_fg_color", t.text.to_string()),
        ("popover_bg_color", t.raised.to_string()),
        ("popover_fg_color", t.text.to_string()),
        ("sidebar_bg_color", t.panel.to_string()),
        ("sidebar_fg_color", t.text.to_string()),
    ];
    let mut css = String::from("/* Written by ValkyrieOS Settings from your theme. Changes here are overwritten. */\n");
    for (name, value) in colours {
        css.push_str(&format!("@define-color {name} {value};\n"));
    }
    css
}

/// The two settings files that tell GTK programs the theme is dark or light.
pub fn gtk_settings(settings: &Settings) -> String {
    let dark = settings.theme != "light";
    let icons = if dark { "Papirus-Dark" } else { "Papirus-Light" };
    format!(
        "[Settings]\ngtk-application-prefer-dark-theme={}\ngtk-icon-theme-name={icons}\ngtk-cursor-theme-size=24\ngtk-decoration-layout=appmenu:minimize,maximize,close\n",
        u8::from(dark)
    )
}

/// qt6ct's colour scheme: every role of a Qt 6.6 palette, in the order Qt numbers them.
pub fn qt_colors(settings: &Settings) -> String {
    let t = theme(&settings.theme);
    let accent = accent_for(settings);
    let roles = [
        t.text.to_string(),                  // WindowText
        t.raised.to_string(),                // Button
        mix(t.raised, "#FFFFFF", 0.18),      // Light
        mix(t.raised, "#FFFFFF", 0.08),      // Midlight
        mix(t.panel, "#000000", 0.35),       // Dark
        t.border.to_string(),                // Mid
        t.text.to_string(),                  // Text
        "#FFFFFF".to_string(),               // BrightText
        t.text.to_string(),                  // ButtonText
        t.panel.to_string(),                 // Base
        t.bg.to_string(),                    // Window
        "#000000".to_string(),               // Shadow
        accent.to_string(),                  // Highlight
        on_accent(t).to_string(),            // HighlightedText
        accent.to_string(),                  // Link
        mix(accent, "#B48EAD", 0.5),         // LinkVisited
        t.raised.to_string(),                // AlternateBase
        t.bg.to_string(),                    // NoRole
        t.raised.to_string(),                // ToolTipBase
        t.text.to_string(),                  // ToolTipText
        t.dim.to_string(),                   // PlaceholderText
        accent.to_string(),                  // Accent
    ];
    let line = |roles: &[String]| roles.iter().map(|c| argb(c)).collect::<Vec<_>>().join(", ");
    // Text on anything that is switched off is drawn in the dim colour.
    let mut off = roles.to_vec();
    for i in [0, 6, 8] {
        off[i] = mix(&roles[i], t.bg, 0.55);
    }
    format!(
        "[ColorScheme]\nactive_colors={}\ninactive_colors={}\ndisabled_colors={}\n",
        line(&roles),
        line(&roles),
        line(&off)
    )
}

/// qt6ct's own settings: use Fusion drawing with the colours above.
pub fn qt_settings(settings: &Settings, colours: &std::path::Path) -> String {
    let icons = if settings.theme == "light" { "Papirus-Light" } else { "Papirus-Dark" };
    format!(
        "[Appearance]\ncolor_scheme_path={}\ncustom_palette=true\nicon_theme={icons}\nstandard_dialogs=default\nstyle=Fusion\n",
        colours.display()
    )
}

/// KDE Frameworks 6 (`KColorScheme` / Konsole / KDE File Dialog) colour scheme in `kdeglobals`.
/// Without this file, KF6 apps ignore `qt6ct` and fall back to Breeze Light toolbars and headers.
pub fn kde_globals(settings: &Settings) -> String {
    let t = theme(&settings.theme);
    let accent = accent_for(settings);
    let on = on_accent(t);
    let icons = if t.id == "light" { "Papirus-Light" } else { "Papirus-Dark" };
    let positive = if t.id == "light" { "#3E7A3C" } else { "#A3BE8C" };
    let neutral = if t.id == "light" { "#9E6B14" } else { "#EBCB8B" };
    let negative = if t.id == "light" { "#B83B45" } else { "#BF616A" };
    let visited = if t.id == "light" { "#7D5482" } else { "#B48EAD" };
    let sel_alt = mix(accent, t.bg, 0.25);

    let group = |header: &str, bg_norm: &str, bg_alt: &str, fg_norm: &str, fg_act: &str, fg_inact: &str| {
        format!(
            "[{header}]\n\
             BackgroundAlternate={}\n\
             BackgroundNormal={}\n\
             DecorationFocus={}\n\
             DecorationHover={}\n\
             ForegroundActive={}\n\
             ForegroundInactive={}\n\
             ForegroundLink={}\n\
             ForegroundNegative={}\n\
             ForegroundNeutral={}\n\
             ForegroundNormal={}\n\
             ForegroundPositive={}\n\
             ForegroundVisited={}\n\n",
            rgb_csv(bg_alt),
            rgb_csv(bg_norm),
            rgb_csv(accent),
            rgb_csv(accent),
            rgb_csv(fg_act),
            rgb_csv(fg_inact),
            rgb_csv(accent),
            rgb_csv(negative),
            rgb_csv(neutral),
            rgb_csv(fg_norm),
            rgb_csv(positive),
            rgb_csv(visited),
        )
    };

    let mut out = String::from(
        "# Written by ValkyrieOS Settings from your theme. Changes here are overwritten.\n\n\
         [ColorEffects:Disabled]\n\
         Color=56,56,56\n\
         ColorAmount=0\n\
         ColorEffect=0\n\
         ContrastAmount=0.65\n\
         ContrastEffect=1\n\
         IntensityAmount=0.1\n\
         IntensityEffect=2\n\n\
         [ColorEffects:Inactive]\n\
         ChangeSelectionColor=true\n\
         Color=112,111,110\n\
         ColorAmount=0.025\n\
         ColorEffect=2\n\
         ContrastAmount=0.1\n\
         ContrastEffect=2\n\
         Enable=false\n\
         IntensityAmount=0\n\
         IntensityEffect=0\n\n",
    );
    out.push_str(&group("Colors:Button", t.raised, t.panel, t.text, accent, t.dim));
    out.push_str(&group("Colors:Complementary", t.bg, t.panel, t.text, accent, t.dim));
    out.push_str(&group("Colors:Header", t.panel, t.bg, t.text, accent, t.dim));
    out.push_str(&group("Colors:Header][Inactive", t.bg, t.panel, t.dim, accent, t.dim));
    out.push_str(&group("Colors:Selection", accent, &sel_alt, on, on, on));
    out.push_str(&group("Colors:Tooltip", t.raised, t.panel, t.text, accent, t.dim));
    out.push_str(&group("Colors:View", t.panel, t.raised, t.text, accent, t.dim));
    out.push_str(&group("Colors:Window", t.bg, t.panel, t.text, accent, t.dim));
    out.push_str(&format!(
        "[General]\n\
         ColorScheme=Valkyrie\n\
         Name=Valkyrie\n\
         shadeSortColumn=true\n\n\
         [Icons]\n\
         Theme={icons}\n\n\
         [KDE]\n\
         contrast=4\n\n\
         [WM]\n\
         activeBackground={}\n\
         activeBlend={}\n\
         activeForeground={}\n\
         inactiveBackground={}\n\
         inactiveBlend={}\n\
         inactiveForeground={}\n",
        rgb_csv(t.panel),
        rgb_csv(t.text),
        rgb_csv(t.text),
        rgb_csv(t.bg),
        rgb_csv(t.dim),
        rgb_csv(t.dim),
    ));
    out
}

fn write_if_changed(path: &std::path::Path, text: &str) {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return;
    }
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, text);
}

fn is_valkyrie_desktop(xdg_current_desktop: Option<&str>) -> bool {
    xdg_current_desktop.is_some_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("Valkyrie")))
}

/// Whether this process is running inside a ValkyrieOS desktop session.
/// Standalone apps (such as Yggdrasil Files on CachyOS/KDE or GNOME) must never
/// overwrite the host desktop's `kdeglobals`, GTK, or `qt6ct` configuration.
pub fn in_valkyrie_session() -> bool {
    is_valkyrie_desktop(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}

fn export_to(base: &std::path::Path, settings: &Settings) {
    write_if_changed(&base.join("gtk-3.0/gtk.css"), &gtk_css(settings));
    write_if_changed(&base.join("gtk-4.0/gtk.css"), &gtk_css(settings));
    write_if_changed(&base.join("gtk-3.0/settings.ini"), &gtk_settings(settings));
    write_if_changed(&base.join("gtk-4.0/settings.ini"), &gtk_settings(settings));
    let colours = base.join("qt6ct/colors/valkyrie.conf");
    write_if_changed(&colours, &qt_colors(settings));
    write_if_changed(&base.join("qt6ct/qt6ct.conf"), &qt_settings(settings, &colours));
    write_if_changed(&base.join("kdeglobals"), &kde_globals(settings));
}

/// Write the theme where GTK 3, GTK 4, Qt and KDE Frameworks programs look for one. Called
/// whenever the settings change; a file that would not change is left alone.
///
/// Only runs inside a ValkyrieOS session (`XDG_CURRENT_DESKTOP` contains `Valkyrie`) so
/// standalone Valkyrie apps never clobber another desktop's theme or icon settings.
pub fn export(settings: &Settings) {
    if !in_valkyrie_session() {
        return;
    }
    export_to(&glib_config_dir(), settings);
}

fn glib_config_dir() -> std::path::PathBuf {
    crate::dirs::config()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valkyrie_session_detection() {
        assert!(is_valkyrie_desktop(Some("Valkyrie")));
        assert!(is_valkyrie_desktop(Some("valkyrie:wlroots")));
        assert!(!is_valkyrie_desktop(Some("KDE")));
        assert!(!is_valkyrie_desktop(Some("GNOME")));
        assert!(!is_valkyrie_desktop(Some("")));
        assert!(!is_valkyrie_desktop(None));
    }

    #[test]
    fn kde_globals_writes_dark_nordic_sections() {
        let settings = Settings::default();
        let out = kde_globals(&settings);
        assert!(out.contains("[Colors:Window]\nBackgroundAlternate=22,26,34\nBackgroundNormal=13,15,20\n"));
        assert!(out.contains("[Colors:Header]\nBackgroundAlternate=13,15,20\nBackgroundNormal=22,26,34\n"));
        assert!(out.contains("[General]\nColorScheme=Valkyrie\n"));
        assert!(out.contains("[Icons]\nTheme=Papirus-Dark\n"));
    }

    #[test]
    fn kde_globals_tracks_light_theme_and_accent() {
        let mut settings = Settings::default();
        settings.theme = "light".into();
        settings.accent = "crimson".into();
        let out = kde_globals(&settings);
        assert!(out.contains("[Colors:Window]\nBackgroundAlternate=229,233,240\nBackgroundNormal=236,239,244\n"));
        assert!(out.contains("DecorationFocus=191,97,106\n"));
        assert!(out.contains("[Icons]\nTheme=Papirus-Light\n"));
    }
}
