fn main() {
    use std::os::unix::process::CommandExt;
    let arg = std::env::args_os().nth(1);
    let mode = match arg.as_deref().and_then(|value| value.to_str()) {
        None if arg.is_none() => Some("area"),
        Some("--area") => Some("area"),
        Some("--screen") => Some("screen"),
        _ => None,
    };
    if let Some(mode) = mode {
        // Let the menu or the search overlay close before grabbing the screen.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let error = std::process::Command::new("valkyrie-screenshot").arg(mode).exec();
        eprintln!("could not start the screenshot tool: {error}");
        std::process::exit(1);
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Snip", "Snip.qml"));
}
