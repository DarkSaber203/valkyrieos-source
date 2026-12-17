# valkyrie-lock

ValkyrieOS's Wayland lock screen (`ext-session-lock-v1`), written in pure Rust with
`smithay-client-toolkit`, `tiny-skia`, `cosmic-text`, and `image`.

Odin starts `valkyrie-lock` over a private Wayland socket (`Super+L` or idle lock) so no unprivileged
program can lock or unlock the session. If it exits before unlocking, Odin keeps the screen locked and
restarts it with `--relock`.

## Features
- Password and optional fingerprint authentication through PAM (`valkyrie-lock` and `valkyrie-lock-fingerprint`)
- On resume, a system-sleep hook restarts an already-running `fprintd` after a short device re-enumeration delay, so
  a fingerprint verify interrupted by suspend does not leave the daemon stuck for the next unlock.
- Optional lock-screen now-playing label in Settings > Lock screen & Privacy; off by default. The dedicated media keys
  control playback while locked, as before. Tried in a KVM VM on 2026-12-15 with Bragi playing: the card grows to fit
  "Artist — Title" and the hint, a wrong password is refused and the right one unlocks.
- Refuses to lock accounts that have no password set (unless `--relock` is passed)
- Blurred wallpaper background, frosted translucent card following `window_opacity`, clock (12h/24h from
  `clock_24h`), date, circular user profile photo (from `/var/lib/AccountsService/icons/USER` or `~/.face`,
  decoded via header magic bytes) or initial fallback, username, password dots, wrong-password shake animation,
  Caps Lock indicator, and High Contrast mode (solid black background, thick white/yellow outlines)
- The lock screen resolves time-of-day and slideshow backgrounds as stills. Wallpaper Engine uses a static project
  preview and videos can use a cached thumbnail. A missing or undecodable image falls back to the default wallpaper.
  The lock process never launches a player or web host. The new sources still need a lock/unlock check in Odin.
- Zero GTK, GLib, Pango, Cairo, or Qt dependencies (`ldd` links only `libpam`, `libxkbcommon`, `libgcc_s`,
  `libm`, `libc`, and PAM's helper libraries)

## Build and test
Needs `libxkbcommon` and PAM:
```bash
cargo build --release --locked
cargo test --release --locked
```

## Not there yet
- Tried in the test VM (QEMU/KVM): locking via `Super+L`, blurred wallpaper, circular profile photo from
  `/var/lib/AccountsService/icons/USER`, password dots, wrong-password feedback, Caps Lock indicator, PAM unlock
  back to desktop, and High Contrast + 24-hour clock mode.
- Not tried: fingerprint reader (`fprintd`) or resume recovery on hardware, multiple monitors, high-DPI displays, or
  other real hardware.
