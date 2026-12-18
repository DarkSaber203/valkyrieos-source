# ValkyrieOS Native Apps (`apps/`)

100% local, native Rust desktop applications for ValkyrieOS built with [`iced`](https://iced.rs/) (Wayland/wgpu with `tiny-skia` software fallback) and styled with layered frosted glassmorphism matching ValkyrieOS's live theme settings (`~/.config/valkyrie/settings.conf`).

Zero GTK and zero Electron. Skaði fetches forecasts from Open-Meteo. Ratatoskr opens the URLs the user enters; its welcome page is local and does not make a network request.

## Workspace layout

| Crate | Codename | Purpose |
| --- | --- | --- |
| `valkyrie-theme` | — | Live theme loader from `valkyrie-core`, frosted-glass `iced` container/button/slider/editor styles, frameless CSD title bar, pure-Rust `zbus` MPRIS2 D-Bus server, and pure-Rust `zbus` XDG `FileChooser` (`OpenFile` + `SaveFile`) portal client. |
| `valkyrie-music` | **Bragi** | Pure-local audio player: `symphonia` + `cpal` playback (FLAC, MP3, OGG, WAV, AAC/M4A), `lofty` metadata & embedded cover art, `rusqlite` local folder indexing & playlists, cached `symphonia` waveform seekbar, and MPRIS2 controls. A sidebar (Now playing, Songs, Albums, Artists, Favourites, your playlists), album and artist pages, search in the title bar, and a player bar on every page. |
| `valkyrie-video` | **Freyja** | Pure-local video player: direct `libmpv` (`vo=libmpv`, `hwdec=auto-copy` VA-API/NVDEC + software render fallback), auto-hiding floating glass OSD, chapter-aware timeline scrubber, audio/subtitle/chapter popover, playback speed toggle, slide-out glass playlist sidebar, repeat Off/Playlist/One control (Off by default; playback stops at the end unless repeat is enabled), and MPRIS2 controls. |
| `valkyrie-mimir` | **Mímir** | Quick notes: notebook in `~/Documents/Notes/` (shared with Notes, `.pinned`-compatible), auto-save and search. New notes are `.txt` named after their first words (`valkyrie_core::note_names`, the same naming as Notes); older `.md` notes still open, with a Markdown preview. Text files no longer open in Mímir by default: that is Saga's job. |
| `valkyrie-editor` | **Saga** | Text editor for files (default for text, Markdown, code and settings files): tabs, Open/Save/Save As through the XDG portal, Find & Replace (match case, F3), undo/redo (typing grouped), syntax colours (iced `highlighter`, syntect), Tab indents, asks before closing unsaved work, keeps line endings (LF/CRLF), the last newline and file permissions, writes through a temporary file. Refuses non-text files. Command `saga`. |
| `valkyrie-weather` | **Skaði** | Weather: place search, up to 12 saved places, optional approximate city-level location via GeoClue, current conditions / 24, 48 or 72 hourly points / 7 days, temperature and precipitation chart, forecast insights (drier/rain window, temperature trend, daylight duration), hourly wind and UV, forecasted AQI + particulate/ozone/pollen details, configurable auto-refresh, per-place offline cache, opt-in forecast heads-ups, °C/°F (default from locale), and a canvas sky (clear day/night with stars and aurora, clouds, fog, drizzle, rain, snow, thunder) that follows desktop reduced-motion. `SKADI_DEMO=rain` (etc.) shows a sky for testing. Command `skadi`. |
| `valkyrie-gallery` | **Baldr - Gallery** | Photo and video gallery: `~/Pictures` plus folders added in Setup, indexed in `~/.local/share/valkyrie/gallery.db` (SQLite); newest first in justified rows, grouped by month or day. The **On this day** view brings back local photos and videos from the same date in earlier years. **Archive** hides items from the main timeline but keeps them in Archive, Favourites, folders and albums. Video tiles have play badges and open an in-gallery libmpv viewer with play/pause, seeking, volume/mute, speed selection, audio/subtitle track selection, fullscreen, repeat off/all/one, keyboard controls and next/previous videos; the standalone Freyja player remains available. Supports Folders, Albums, Favourites, search (name, folder, camera, date), Ctrl/Shift multi-select, details panel (EXIF via `kamadak-exif`: date taken, camera, lens, exposure), and ffmpeg-generated video thumbnails in the freedesktop cache. The gocryptfs passphrase-protected Locked Folder accepts selected photos (not videos); plaintext is mounted only while unlocked, and Baldr does not save the passphrase or vault-photo metadata/thumbnails. Photo lightbox: screen-sized decode, wheel/Ctrl+wheel/touchpad zoom and drag to move, `0` fit, `R` turns the view (never the file), slideshow with 2/4/8/15-second intervals, filmstrip, Trash, "Edit in Ullr" (when `valkyrie-snip` is installed), "Set as wallpaper" (this desktop or every desktop; only in a ValkyrieOS session). `baldr picture.jpg` opens that folder's pictures in the lightbox, while a video path starts the in-gallery viewer. Kvasir stays the default picture viewer, and Freyja stays the default video player. Command `baldr`. |
| `valkyrie-terminal` | **Týr** | Terminal (binary `valkyrie-term`; the shell's `valkyrie-terminal` wrapper, Super+Return and Files' "Open terminal here" start it). `alacritty_terminal` for the terminal itself (xterm-256color, truecolor, alternate screen, bracketed paste, mouse reporting, OSC 0/2 titles, OSC 8 links, OSC 52 copy, 10,000 lines of scrollback). Tabs (the tab strip stays visible so the plus button is available from the first tab), per-tab custom names (pencil button or right-click > Rename active tab; blank restores the live shell/program title; names last for the current window), split panes, search, copy and paste (and the primary selection), right-click menu, text size; box and block characters drawn as shapes; the ValkyrieOS colours on glass. One process a window, ending with its last program, so callers can wait on it. `TYR_DEBUG=1` logs resizes. Command `tyr`. |
| `valkyrie-docs` | **Forseti** | Document reader for PDF, comic books (`.cbz`, `.cbr`), EPUB books and Markdown. PDF pages are drawn by poppler-cpp through a small C++ shim (`src/shim.cpp`), in a background thread, only for the pages in view (with HiDPI scale factor support); the contents list comes from poppler's `pdftohtml -xml`. Fit width, fit page or a percentage; two pages side by side with separate cover-page mode; turning by 90°; dark paper (applied to both pages and sidebar thumbnails); thumbnails, contents, bookmarks and annotations (highlights in 4 colours + page notes) in a sidebar; search with every hit marked; reading-order stream text selection, Ctrl+C to copy (also fills primary selection) and Ctrl+H to highlight; password-protected PDFs; CUPS print dialog (`lpstat`/`lp`) with printer, page-range, copies, two-sided and orientation options. Comic books and EPUB books are unpacked with `bsdtar` (falling back to `unrar`/`7z` for solid RAR5 `.cbr`) into a private folder under `$XDG_RUNTIME_DIR` that is removed on close; EPUB chapters are reflowed as text. The page, zoom, layout, bookmarks and annotations of each document are remembered in `~/.local/state/valkyrie/docs.json` (mode 600). Command `forseti`. |
| `vefr-engine` | **Vefr** | Ratatoskr's original Rust page engine: HTML tokenization, basic CSS styling, URL resolution, form/image descriptors, and a bounded literal-script subset. A library linked into Ratatoskr, not a separate installed app. |
| `valkyrie-ratatoskr` | **Ratatoskr** | Experimental web browser powered by Vefr; address bar, links, Back/Forward/Reload/Home, bounded PNG/JPEG/WebP/GIF images, basic GET/POST URL-encoded forms, and temporary session cookies. `curl` handles HTTP(S) transport, redirects, decompression and certificate checks. Command `ratatoskr`. It does not set itself as the default browser. |

## Keyboard shortcuts

### `valkyrie-music`
- `Space`: Play / Pause
- `Left` / `Right`: Seek −5 s / +5 s
- `Shift+Left` / `Shift+Right`: Previous / Next track
- `Up` / `Down`: Volume +5% / −5%
- `M`: Mute / Unmute
- `S`: Toggle Shuffle
- `R`: Cycle Repeat (Off → All → One)
- `Ctrl+F`: Search; `Escape`: clear the search, or leave an album or artist

### `valkyrie-video`
- `Space`: Play / Pause
- `Left` / `Right`: Seek −5 s / +5 s
- `Shift+Left` / `Shift+Right`: Seek −30 s / +30 s
- `Up` / `Down`: Volume +5% / −5%
- `M`: Mute / Unmute
- `F`: Toggle Fullscreen
- `P`: Toggle slide-out Playlist sidebar
- `R`: Cycle Repeat (Off → Playlist → One)
- `Escape`: Close track popover / playlist or exit fullscreen

### `valkyrie-gallery` (**Baldr - Gallery**)
- `Space`: Play / Pause video; toggle slideshow in the photo lightbox
- `Left` / `Right`: Seek −5 s / +5 s in video; previous / next photo in lightbox
- `Shift+Left` / `Shift+Right`: Seek −30 s / +30 s in video
- `Up` / `Down`: Volume +5% / −5% in video
- `M`: Mute / Unmute video
- `]`: Cycle video speed
- `R`: Cycle video repeat (Off → Playlist → One)
- `F` / `F11`: Toggle video fullscreen
- `T`: Choose audio or subtitle track
- `Escape`: Close the video viewer or return from the photo lightbox
- In the photo lightbox, `]` cycles the slideshow interval (2, 4, 8 or 15 seconds); the button beside Slideshow does the same.

### `valkyrie-editor` (**Saga**)
- `Ctrl+N` / `Ctrl+T`: New tab; `Ctrl+W`: Close tab; `Ctrl+Tab` / `Ctrl+Shift+Tab`: Next / previous tab
- `Ctrl+O`: Open; `Ctrl+S` / `Ctrl+Shift+S`: Save / Save As; `Ctrl+Q`: Quit (asks about unsaved tabs)
- `Ctrl+Z` / `Ctrl+Shift+Z` or `Ctrl+Y`: Undo / Redo
- `Ctrl+F`: Find; `Ctrl+H`: Find & Replace; `Enter`, `F3`, `Ctrl+G`: Next; `Shift+F3`, `Ctrl+Shift+G`: Previous; `Escape`: close
- `Ctrl+=` / `Ctrl+-`: Bigger / smaller text

### `valkyrie-mimir` (**Mímir**)
- `Ctrl+N`: New notebook note
- `Ctrl+O`: Open text/Markdown file (native KDE portal)
- `Ctrl+S` / `Ctrl+Shift+S`: Save / Save As
- `Ctrl+P`: Toggle split Markdown preview
- `Ctrl+B`: Toggle sidebar
- `Ctrl+=` / `Ctrl+-`: Increase / decrease editor font size

## Build, test, and install

Host build dependencies on Arch/CachyOS: `rust`, `alsa-lib`, `sqlite`, `mpv`, `pkgconf`.

```bash
cd apps
cargo build --release --offline --locked
cargo test --release --offline --locked
make DESTDIR=/tmp/stage PREFIX=/usr install
```

## Not there yet

- **Ratatoskr** remains an experiment. It renders text blocks and bitmap images up to 6 MiB/12 megapixels, with a small CSS subset (tag/class/id selectors, text colour, bold, italic). Forms support text/email/password/number/search/hidden/checkbox fields and textareas, GET and URL-encoded POST; password submissions require same-origin HTTPS POST. Cookies live in a temporary file and normally disappear when Ratatoskr exits. The literal script subset handles `document.write('...')`, `document.title='...'`, and `document.getElementById('...').textContent='...'`; other JavaScript and external scripts are skipped and counted in the status line. It does **not** run general JavaScript, support modern account flows reliably, provide a browser security sandbox, handle multipart uploads, CSS layout boxes, tabs, downloads, persistent storage, web fonts, or an accessibility tree. Its HTML parser is not HTML5 conforming. Do not use it for real accounts or sensitive browsing. Local HTTP/image/cookie/POST tests pass, and the local welcome page stayed open for eight seconds under headless Weston. Interactive UI, TLS sites, real accounts, VM and ISO have not been tried yet.

- **Forseti** reflows EPUB books as plain formatted text: no pictures, tables or the book's own styles. Text
  selection is reading-order stream selection on a single page at a time (no cross-page drag selection). PDF
  annotations (highlights + notes) are saved locally in `~/.local/state/valkyrie/docs.json` rather than written back into
  PDF files, and PDF form filling is not implemented yet. Not tried yet: very large PDFs (hundreds of pages of scans),
  a real printer, drag and drop, HiDPI scale factor changes, a `.cbr` that is really RAR (only a zip-based `.cbr` was
  opened, in a VM, 2026-12-14; the print dialog was tried there with no printer set up), and the GPU renderer on real
  hardware.

- **Týr** has a Terminal settings panel (right-click > Terminal settings… or Ctrl+,) for font size, System/Dark/Light/
  High contrast palette, and scrollback length (1,000–50,000 lines). Choices persist in
  `~/.config/valkyrie/terminal.json`; font and palette changes apply immediately, and scrollback applies to new panes.
  Shell command history is zsh's `~/.zsh_history`, configured by `valkyrie-shell`'s `/etc/zsh/zshrc`; Týr's scrollback
  is separate and lasts only for the current pane. The system zsh defaults were corrected in `valkyrie-shell 0.7.0-96`
  so an existing user's zsh history saves across Týr launches.
  Closing Týr while a foreground program is running now asks whether to keep the window open or close anyway; an idle
  shell closes without an extra prompt. Only closing the window asks, not closing a tab or pane. Týr speaks the Kitty
  keyboard protocol for key presses: ambiguous keys (Esc, Ctrl+I, Shift+Enter) get their own codes, typing and
  arrows keep the usual ones, and shifted keys and associated text are reported when asked (those two by unit test
  only). Repeat and release events and the base-layout key are still unsupported. It has no ligatures and draws rounded box corners square. Not tried yet: vim, less, man and ssh (not on
  the live ISO), a sudo password prompt, input methods, HiDPI,
  the GPU renderer on real hardware, and very fast output.
  Tabs can be renamed with the pencil button or right-click > Rename active tab…; an empty name restores the live
  shell/program title. Custom names are held in memory for the current window and are not saved between launches.

- **Baldr - Gallery** shows JPEG, PNG, WebP, GIF (first frame only), BMP, TIFF, SVG/SVGZ (via `resvg`), AVIF, HEIC/HEIF, camera RAW (with optional decoder tools), and common local video formats. The timeline groups newest-first by month, or by individual local calendar day, and **On this day** shows items from the same month/day in earlier years. Search includes dates as well as names, folders and camera details. **Archive** is a local organization flag in `gallery.db`: archived items leave the main timeline and Memories view and remain visible in Archive, Favourites, folders, albums and search within those pages. Video tiles use cached ffmpeg thumbnails and open in Baldr's in-gallery libmpv player, with play/pause, seek, volume/mute, speed, audio/subtitle track selection, fullscreen, and repeat Off/Playlist/One controls (`R`). The playlist advances automatically; repeat mode decides whether it wraps, repeats the current item, or stops at the end. Video indexing is unit-tested, shared libmpv initialization and frame rendering pass tests, and the viewer builds; the in-gallery controls have not yet been tried in a VM. The photo lightbox slideshow interval cycles through 2, 4, 8 and 15 seconds (`]`). Per-photo rotation is saved in `gallery.db` and applied to the grid and lightbox without modifying the source file. The lightbox opens at up to 3200 px across and decodes full native resolution in the background when zooming past `1.25×` fit. Its passphrase-protected **Locked Folder** encrypts selected regular photo files with gocryptfs; videos are intentionally excluded. Baldr removes successfully moved originals from its library and shared thumbnail cache, and does not persist vault metadata or thumbnails. The vault is mounted while unlocked and Baldr attempts to unmount it when locked or closed. Keep a separate backup of the passphrase: forgetting it makes the vault unrecoverable. Moving a file cannot guarantee secure erasure of old disk, snapshot or backup copies. AVIF, HEIC, SVG and a linear DNG were each opened once in a VM (2026-12-14), and a rotation survived a restart; real camera RAW files (CR2, NEF, ARW…) were not tried. The new vault has passed unit tests but has **not** been mounted or tried in a VM; this environment lacks gocryptfs and `/dev/fuse`. Not tried yet: "Add folder…" (through the portal), embedded video playback/thumbnails in a VM, or a library of thousands of photos; the earlier VM test had 35 pictures. Two iced 0.13 limits shape the code: a cropped picture (`ContentFit::Cover`) draws outside a scrolling list, so the grid uses justified rows instead of square crops; and a canvas does not clip, so the lightbox's canvas sits in a stack layer, which does.

- **Saga** has no line-number gutter and no horizontal scrolling (iced 0.13's editor has neither), so long lines always wrap. Moving the cursor to a find match rebuilds the editor's text (iced has no "set cursor"), which is fine for ordinary files but slow for very large ones. Not tried yet: very large files, right-to-left text.
- **Skaði** animates at about 30 frames a second while its window has the focus and 4 a second otherwise (iced 0.13 cannot tell when a window is fully hidden); the Animated sky setting and desktop reduced-motion setting stop it. Forecast requests go to Open-Meteo and include the chosen place's coordinates; GeoClue is only contacted when the user explicitly requests current location; GeoClue is not on the ISO (an optional dependency), so "Use current location" shows a message until it is installed, and it was never tried with GeoClue running. A virgl VM run (2026-12-14) initially showed the chart line but not its precipitation bars or point dots. I increased bar contrast and added a dark halo around temperature markers. The rebuilt 2026-12-14 ISO was tried in UEFI QEMU: Skaði found Oslo, Norway and showed the live forecast, with the temperature curve and markers visible. The chart's lower edge was partly below the window viewport during this check. Air quality is a model forecast, not a sensor reading, and is omitted if its optional endpoint fails. Forecast heads-up notices are heuristic, not official warnings, and run only while Skaði is open. The new forecast-insights panel uses the next 12 hourly entries to estimate a drier window or upcoming rain, show a short temperature trend and today’s daylight duration; hourly cards also show wind and elevated UV. These were seen in a VM on 2026-12-17. Radar/satellite maps, government warning feeds, background notifications while closed, and a fully translated forecast UI remain open. Open-Meteo requires attribution and its free API is limited to non-commercial use under CC BY 4.0; commercial distribution needs a paid API plan. See [Open-Meteo's terms](https://open-meteo.com/en/terms).

- **Bragi** (redesigned 2026-12-16): tried in a VM with 64 songs and once with 6,144. Not tried: real hardware, real
  collections with mixed tags, "Add a folder…" and "Open files…" through the portal since the redesign. With thousands
  of songs the scroll bar's handle gets very small (iced 0.13 has no minimum). Songs in a playlist cannot be reordered.
- **Gapless audio transitions** in `valkyrie-music` open the next file when the current track ends rather than pre-buffering the decoder ring.
- **Zero-copy OpenGL/DMA-BUF video upload** in `valkyrie-video`: frames are decoded with hardware acceleration (`hwdec=auto-copy`, VA-API/NVDEC on real GPUs) and rendered through `libmpv`'s `MPV_RENDER_API_TYPE_SW` path into `iced`'s texture uploader so the player also works reliably in software-rendered VMs. Switching to a zero-copy `wgpu` GL/Vulkan interop path for 4K60 playback is a future optimization.
- **Freyja's window** can open partly off a small screen (seen in the 1280×800 VM: placed at x≈180 with its
  1120 px width); not changed in Run 15. Ctrl+Q does not quit it (only the ✕ does).
- **Drag-and-drop files onto the window**: opening files works via CLI arguments, `.desktop` MIME associations, and the native XDG `FileChooser` portal; drag-and-drop is not wired yet.
