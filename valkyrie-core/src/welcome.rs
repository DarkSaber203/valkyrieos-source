//! What the Welcome app says, in each of its languages, and the files it keeps. No toolkit here.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::{json, Value};

use crate::dirs;

pub const LINKS: &str = "/usr/share/valkyrieos/welcome-links.conf";

/// Every piece of text on the page, in one language.
pub struct Words {
    pub code: &'static str,
    pub language: &'static str,
    pub welcome: &'static str,
    pub thanks: &'static str,
    pub about: &'static str,
    pub documentation: &'static str,
    pub support: &'static str,
    pub project: &'static str,
    pub readme: &'static str,
    pub release: &'static str,
    pub wiki: &'static str,
    pub forum: &'static str,
    pub software: &'static str,
    pub involved: &'static str,
    pub development: &'static str,
    pub donate: &'static str,
    pub set_up: &'static str,
    pub flathub: &'static str,
    pub yay: &'static str,
    pub secure_boot: &'static str,
    pub fingerprint: &'static str,
    pub installation: &'static str,
    pub installer: &'static str,
    pub at_start: &'static str,
}

pub const LANGUAGES: [Words; 5] = [
    Words {
        code: "en",
        language: "English",
        welcome: "Welcome to ValkyrieOS!",
        thanks: "Thank you for choosing ValkyrieOS.",
        about: "It is built for speed, games and a desktop that looks the way you want. The buttons below help you \
                find your way around, get help and finish setting up.",
        documentation: "DOCUMENTATION",
        support: "SUPPORT",
        project: "PROJECT",
        readme: "Read me",
        release: "Release info",
        wiki: "Arch Wiki",
        forum: "CachyOS forum",
        software: "Software",
        involved: "Get involved",
        development: "Development",
        donate: "Donate",
        set_up: "SET UP",
        flathub: "Enable Flathub",
        yay: "Install yay (AUR)",
        secure_boot: "Secure Boot",
        fingerprint: "Fingerprint",
        installation: "INSTALLATION",
        installer: "Launch installer",
        at_start: "Launch at start",
    },
    Words {
        code: "es",
        language: "Español",
        welcome: "¡Te damos la bienvenida a ValkyrieOS!",
        thanks: "Gracias por elegir ValkyrieOS.",
        about: "Está hecho para la velocidad, los juegos y un escritorio a tu gusto. Los botones de abajo te ayudan \
                a orientarte, pedir ayuda y terminar la configuración.",
        documentation: "DOCUMENTACIÓN",
        support: "AYUDA",
        project: "PROYECTO",
        readme: "Léeme",
        release: "Versión",
        wiki: "Wiki de Arch",
        forum: "Foro de CachyOS",
        software: "Programas",
        involved: "Participa",
        development: "Desarrollo",
        donate: "Donar",
        set_up: "CONFIGURACIÓN",
        flathub: "Activar Flathub",
        yay: "Instalar yay (AUR)",
        secure_boot: "Arranque seguro",
        fingerprint: "Huella dactilar",
        installation: "INSTALACIÓN",
        installer: "Abrir el instalador",
        at_start: "Abrir al iniciar",
    },
    Words {
        code: "fr",
        language: "Français",
        welcome: "Bienvenue sur ValkyrieOS !",
        thanks: "Merci d’avoir choisi ValkyrieOS.",
        about: "Il est conçu pour la vitesse, le jeu et un bureau à votre image. Les boutons ci-dessous vous aident \
                à vous repérer, à trouver de l’aide et à terminer la configuration.",
        documentation: "DOCUMENTATION",
        support: "ASSISTANCE",
        project: "PROJET",
        readme: "Lisez-moi",
        release: "Version",
        wiki: "Wiki d’Arch",
        forum: "Forum CachyOS",
        software: "Logiciels",
        involved: "Participer",
        development: "Développement",
        donate: "Faire un don",
        set_up: "CONFIGURATION",
        flathub: "Activer Flathub",
        yay: "Installer yay (AUR)",
        secure_boot: "Secure Boot",
        fingerprint: "Empreinte digitale",
        installation: "INSTALLATION",
        installer: "Lancer l’installateur",
        at_start: "Ouvrir au démarrage",
    },
    Words {
        code: "de",
        language: "Deutsch",
        welcome: "Willkommen bei ValkyrieOS!",
        thanks: "Danke, dass du dich für ValkyrieOS entschieden hast.",
        about: "Es ist für Tempo, Spiele und einen Desktop nach deinem Geschmack gebaut. Die Schaltflächen unten \
                helfen beim Zurechtfinden, bei Fragen und beim Abschließen der Einrichtung.",
        documentation: "DOKUMENTATION",
        support: "HILFE",
        project: "PROJEKT",
        readme: "Lies mich",
        release: "Versionsinfo",
        wiki: "Arch-Wiki",
        forum: "CachyOS-Forum",
        software: "Programme",
        involved: "Mitmachen",
        development: "Entwicklung",
        donate: "Spenden",
        set_up: "EINRICHTEN",
        flathub: "Flathub aktivieren",
        yay: "yay (AUR) installieren",
        secure_boot: "Secure Boot",
        fingerprint: "Fingerabdruck",
        installation: "INSTALLATION",
        installer: "Installation starten",
        at_start: "Beim Anmelden öffnen",
    },
    Words {
        code: "pt",
        language: "Português",
        welcome: "Boas-vindas ao ValkyrieOS!",
        thanks: "Obrigado por escolher o ValkyrieOS.",
        about: "Ele foi feito para velocidade, jogos e uma área de trabalho do seu jeito. Os botões abaixo ajudam \
                você a se localizar, buscar ajuda e terminar a configuração.",
        documentation: "DOCUMENTAÇÃO",
        support: "SUPORTE",
        project: "PROJETO",
        readme: "Leia-me",
        release: "Versão",
        wiki: "Wiki do Arch",
        forum: "Fórum do CachyOS",
        software: "Programas",
        involved: "Participe",
        development: "Desenvolvimento",
        donate: "Doar",
        set_up: "CONFIGURAÇÃO",
        flathub: "Ativar Flathub",
        yay: "Instalar yay (AUR)",
        secure_boot: "Inicialização segura",
        fingerprint: "Impressão digital",
        installation: "INSTALAÇÃO",
        installer: "Abrir o instalador",
        at_start: "Abrir ao iniciar",
    },
];

pub const README: &str = "Super + Space opens the app launcher.\n\
    Super + Return opens a terminal, Super + E opens Files, Super + I opens Settings.\n\
    Super + F maximizes a window, Super + Shift + F makes it fullscreen, Super + Q closes it.\n\
    Super + drag moves a window; Super + right-drag resizes it.\n\
    Print takes a screenshot; Super + Shift + S takes one of an area.\n\
    Super + V shows what you copied lately.\n\
    Super + L locks the screen. Super + Escape opens the power menu.\n\n\
    Right-click almost anything for more.";

pub const SCRIPTS: [&str; 4] = [
    "flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo",
    // yay and the build tools both come from the repositories.
    "flags=-Syu; [ -d /run/archiso ] && flags=-Sy; sudo pacman $flags --needed base-devel git yay",
    "valkyrie-secureboot",
    "valkyrie-fingerprint",
];

/// The language for a code such as "de" or a locale such as "de_DE.UTF-8".
pub fn language(wanted: &str) -> usize {
    let code = wanted.trim().split(['_', '.', '-']).next().unwrap_or_default().to_lowercase();
    LANGUAGES.iter().position(|w| w.code == code).unwrap_or(0)
}

/// `name=address` lines; anything that is not a web address is left out.
pub fn links(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(name, address)| (name.trim().to_string(), address.trim().to_string()))
        .filter(|(_, address)| address.starts_with("https://") || address.starts_with("http://"))
        .collect()
}

pub fn off_file() -> PathBuf {
    dirs::config().join("valkyrie-welcome-off")
}

pub fn language_file() -> PathBuf {
    dirs::config().join("valkyrie-welcome-language")
}

/// Write `content` to `file`, or remove it for `None`.
pub fn remember(file: &Path, content: Option<&str>) {
    let result = match content {
        Some(content) => std::fs::create_dir_all(dirs::config()).and_then(|()| std::fs::write(file, content)),
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    };
    if let Err(e) = result {
        eprintln!("could not save {}: {e}", file.display());
    }
}

/// The language chosen before, or the desktop's.
pub fn saved_language() -> usize {
    let saved = std::fs::read_to_string(language_file()).ok().or_else(|| std::env::var("LANG").ok()).unwrap_or_default();
    language(&saved)
}

pub fn release_info() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |name: &str| {
        release
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(|value| value.trim_matches('"').to_string())
            .unwrap_or_else(|| "unknown".into())
    };
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let odin = std::fs::read_to_string(dirs::runtime().join("odin-version")).unwrap_or_default();
    format!(
        "{}\nRelease: {}\nKernel: {}\nOdin: {}",
        field("PRETTY_NAME"),
        field("BUILD_ID"),
        kernel.trim(),
        if odin.is_empty() { "not running" } else { odin.trim() }
    )
}

impl Words {
    /// Every text, by the name the page uses for it.
    pub fn to_json(&self) -> Value {
        json!({
            "welcome": self.welcome, "thanks": self.thanks, "about": self.about,
            "documentation": self.documentation, "support": self.support, "project": self.project,
            "readme": self.readme, "release": self.release, "wiki": self.wiki, "forum": self.forum,
            "software": self.software, "involved": self.involved, "development": self.development,
            "donate": self.donate, "setUp": self.set_up,
            "steps": [self.flathub, self.yay, self.secure_boot, self.fingerprint],
            "installation": self.installation, "installer": self.installer, "atStart": self.at_start,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_language_from_a_locale() {
        assert_eq!(LANGUAGES[language("de_DE.UTF-8")].code, "de");
        assert_eq!(LANGUAGES[language("pt-BR")].code, "pt");
        assert_eq!(LANGUAGES[language("es\n")].code, "es");
        // Anything not translated, or nothing at all, is English.
        assert_eq!(LANGUAGES[language("ja_JP.UTF-8")].code, "en");
        assert_eq!(LANGUAGES[language("")].code, "en");
    }

    #[test]
    fn only_web_addresses_become_links() {
        let read = links("# a=https://no.example\nwiki = https://wiki.example\nforum=\ndonate=file:///etc/passwd\n");
        assert_eq!(read.len(), 1);
        assert_eq!(read["wiki"], "https://wiki.example");
    }

    #[test]
    fn the_shipped_links_are_readable() {
        let shipped = links(include_str!("../../iso/airootfs/usr/share/valkyrieos/welcome-links.conf"));
        assert!(shipped.contains_key("wiki") && shipped.contains_key("forum"));
    }
}
