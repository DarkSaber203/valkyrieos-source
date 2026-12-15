# ValkyrieOS Native Apps (`apps/`)

100% local, native Rust desktop applications for ValkyrieOS built with [`iced`](https://iced.rs/) (Wayland/wgpu with `tiny-skia` software fallback) and styled with layered frosted glassmorphism matching ValkyrieOS's live theme settings (`~/.config/valkyrie/settings.conf`).

Zero GTK, zero Electron, zero cloud/online streaming or discovery features. The one exception is Skaði, which fetches the forecast from Open-Meteo (free, no account; only the chosen place's coordinates are sent).

## Workspace layout

| Crate | Codename | Purpose |
| --- | --- | --- |
| `valkyrie-theme` | — | Live theme loader from `valkyrie-core`, frosted-glass `iced` container/button/slider/editor styles, frameless CSD title bar, pure-Rust `zbus` MPRIS2 D-Bus server, and pure-Rust `zbus` XDG `FileChooser` (`OpenFile` + `SaveFile`) portal client. |
| `valkyrie-music` | **Bragi** | Pure-local audio player: `symphonia` + `cpal` playback (FLAC, MP3, OGG, WAV, AAC/M4A), `lofty` metadata & embedded cover art, `rusqlite` local folder indexing & playlists, cached `symphonia` waveform seekbar, and MPRIS2 controls. |
| `valkyrie-video` | **Freyja** | Pure-local video player: direct `libmpv` (`vo=libmpv`, `hwdec=auto-copy` VA-API/NVDEC + software render fallback), auto-hiding floating glass OSD, chapter-aware timeline scrubber, audio/subtitle/chapter popover, playback speed toggle, slide-out glass playlist sidebar, and MPRIS2 controls. |
| `valkyrie-mimir` | **Mímir** | Quick notes: notebook in `~/Documents/Notes/` (shared with Notes, `.pinned`-compatible), auto-save and search. New notes are `.txt` named after their first words (`valkyrie_core::note_names`, the same naming as Notes); older `.md` notes still open, with a Markdown preview. Text files no longer open in Mímir by default: that is Saga's job. |
| `valkyrie-editor` | **Saga** | Text editor for files (default for text, Markdown, code and settings files): tabs, Open/Save/Save As through the XDG portal, Find & Replace (match case, F3), undo/redo (typing grouped), syntax colours (iced `highlighter`, syntect), Tab indents, asks before closing unsaved work, keeps line endings (LF/CRLF), the last newline and file permissions, writes through a temporary file. Refuses non-text files. Command `saga`. |
| `valkyrie-weather` | **Skaði** | Weather: place search, up to 12 saved places, optional approximate city-level location via GeoClue, current conditions / 24, 48 or 72 hourly points / 7 days, temperature and precipitation chart, forecasted AQI + particulate/ozone/pollen details, configurable auto-refresh, per-place offline cache, opt-in forecast heads-ups, °C/°F (default from locale), and a canvas sky (clear day/night with stars and aurora, clouds, fog, drizzle, rain, snow, thunder) that follows desktop reduced-motion. `SKADI_DEMO=rain` (etc.) shows a sky for testing. Command `skadi`. |
| `valkyrie-gallery` | **Baldr** | Photo gallery: `~/Pictures` plus folders added in Setup, indexed in `~/.local/share/valkyrie/gallery.db` (SQLite); newest first in months, as justified rows that keep each photo's shape; Folders, Albums, Favourites, search (name, folder, camera, month), Ctrl/Shift multi-select, details panel (EXIF via `kamadak-exif`: date taken, camera, lens, exposure). Thumbnails go in the freedesktop cache (`~/.cache/thumbnails`, read by other file managers too; Files shows pictures from the file itself and uses the cache only for videos). Lightbox: screen-sized decode, wheel/Ctrl+wheel/touchpad zoom and drag to move, `0` fit, `R` turns the view (never the file), slideshow, filmstrip, Trash, "Edit in Ullr" (when `valkyrie-snip` is installed), "Set as wallpaper" (this desktop or every desktop; only in a ValkyrieOS session). `baldr picture.jpg` opens that folder's pictures in the lightbox. Kvasir stays the default picture viewer. Command `baldr`. |
| `valkyrie-terminal` | **Týr** | Terminal (binary `valkyrie-term`; the shell's `valkyrie-terminal` wrapper, Super+Return and Files' "Open terminal here" start it). `alacritty_terminal` for the terminal itself (xterm-256color, truecolor, alternate screen, bracketed paste, mouse reporting, OSC 0/2 titles, OSC 8 links, OSC 52 copy, 10,000 lines of scrollback). Tabs, split panes, search, copy and paste (and the primary selection), right-click menu, text size; box and block characters drawn as shapes; the ValkyrieOS colours on glass. One process a window, ending with its last program, so callers can wait on it. `TYR_DEBUG=1` logs resizes. Command `tyr`. |
| `valkyrie-docs` | **Forseti** | Document reader for PDF, comic books (`.cbz`, `.cbr`), EPUB books and Markdown. PDF pages are drawn by poppler-cpp through a small C++ shim (`src/shim.cpp`), in a background thread, only for the pages in view (with HiDPI scale factor support); the contents list comes from poppler's `pdftohtml -xml`. Fit width, fit page or a percentage; two pages side by side with separate cover-page mode; turning by 90°; dark paper (applied to both pages and sidebar thumbnails); thumbnails, contents, bookmarks and annotations (highlights in 4 colours + page notes) in a sidebar; search with every hit marked; reading-order stream text selection, Ctrl+C to copy (also fills primary selection) and Ctrl+H to highlight; password-protected PDFs; CUPS print dialog (`lpstat`/`lp`) with printer, page-range, copies, two-sided and orientation options. Comic books and EPUB books are unpacked with `bsdtar` (falling back to `unrar`/`7z` for solid RAR5 `.cbr`) into a private folder under `$XDG_RUNTIME_DIR` that is removed on close; EPUB chapters are reflowed as text. The page, zoom, layout, bookmarks and annotations of each document are remembered in `~/.local/state/valkyrie/docs.json` (mode 600). Command `forseti`. |

## Keyboard shortcuts

### `valkyrie-music`
- `Space`: Play / Pause
- `Left` / `Right`: Seek −5 s / +5 s
- `Shift+Left` / `Shift+Right`: Previous / Next track
- `Up` / `Down`: Volume +5% / −5%
- `M`: Mute / Unmute
- `S`: Toggle Shuffle
- `R`: Cycle Repeat (Off → All → One)

### `valkyrie-video`
- `Space`: Play / Pause
- `Left` / `Right`: Seek −5 s / +5 s
- `Shift+Left` / `Shift+Right`: Seek −30 s / +30 s
- `Up` / `Down`: Volume +5% / −5%
- `M`: Mute / Unmute
- `F`: Toggle Fullscreen
- `P`: Toggle slide-out Playlist sidebar
- `Escape`: Close track popover / playlist or exit fullscreen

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
  Closing Týr while a foreground program is running now asks whether to keep the window open or close anyway; an idle
  shell closes without an extra prompt. Only closing the window asks, not closing a tab or pane. Týr speaks the Kitty
  keyboard protocol for key presses: ambiguous keys (Esc, Ctrl+I, Shift+Enter) get their own codes, typing and
  arrows keep the usual ones, and shifted keys and associated text are reported when asked (those two by unit test
  only). Repeat and release events and the base-layout key are still unsupported. It has no ligatures and draws rounded box corners square. Not tried yet: vim, less, man and ssh (not on
  the live ISO), a sudo password prompt, input methods, HiDPI,
  the GPU renderer on real hardware, and very fast output.

- **Baldr** shows JPEG, PNG, WebP, GIF (first frame only), BMP, TIFF, SVG/SVGZ (via `resvg`), and AVIF, HEIC/HEIF, and camera RAW (when `ffmpeg`/`libheif`/`libavif`/`libraw` tools are installed). Per-photo rotation is saved in `gallery.db` and applied to the grid and lightbox without modifying the source file. The lightbox opens at up to 3200 px across and decodes full native resolution in the background when zooming past `1.25×` fit. AVIF, HEIC, SVG and a linear DNG were each opened once in a VM (2026-12-14), and a rotation survived a restart; real camera RAW files (CR2, NEF, ARW…) were not tried. Not tried yet: "Add folder…" (through the portal), and a library of thousands of photos; the earlier VM test had 35 pictures. Two iced 0.13 limits shape the code: a cropped picture (`ContentFit::Cover`) draws outside a scrolling list, so the grid uses justified rows instead of square crops; and a canvas does not clip, so the lightbox's canvas sits in a stack layer, which does.

- **Saga** has no line-number gutter and no horizontal scrolling (iced 0.13's editor has neither), so long lines always wrap. Moving the cursor to a find match rebuilds the editor's text (iced has no "set cursor"), which is fine for ordinary files but slow for very large ones. Not tried yet: very large files, right-to-left text.
- **Skaði** animates at about 30 frames a second while its window has the focus and 4 a second otherwise (iced 0.13 cannot tell when a window is fully hidden); the Animated sky setting and desktop reduced-motion setting stop it. Forecast requests go to Open-Meteo and include the chosen place's coordinates; GeoClue is only contacted when the user explicitly requests current location; GeoClue is not on the ISO (an optional dependency), so "Use current location" shows a message until it is installed, and it was never tried with GeoClue running. A virgl VM run (2026-12-14) initially showed the chart line but not its precipitation bars or point dots. I increased bar contrast and added a dark halo around temperature markers. The rebuilt 2026-12-14 ISO was tried in UEFI QEMU: Skaði found Oslo, Norway and showed the live forecast, with the temperature curve and markers visible. The chart's lower edge was partly below the window viewport during this check. Air quality is a model forecast, not a sensor reading, and is omitted if its optional endpoint fails. Forecast heads-up notices are heuristic, not official warnings, and run only while Skaði is open. The interface does not yet have radar/satellite maps, government warning feeds, background notifications while closed, or a full translated forecast UI. Open-Meteo requires attribution and its free API is limited to non-commercial use under CC BY 4.0; commercial distribution needs a paid API plan. See [Open-Meteo's terms](https://open-meteo.com/en/terms).

- **Gapless audio transitions** in `valkyrie-music` open the next file when the current track ends rather than pre-buffering the decoder ring.
- **Zero-copy OpenGL/DMA-BUF video upload** in `valkyrie-video`: frames are decoded with hardware acceleration (`hwdec=auto-copy`, VA-API/NVDEC on real GPUs) and rendered through `libmpv`'s `MPV_RENDER_API_TYPE_SW` path into `iced`'s texture uploader so the player also works reliably in software-rendered VMs. Switching to a zero-copy `wgpu` GL/Vulkan interop path for 4K60 playback is a future optimization.
- **Freyja's window** can open partly off a small screen (seen in the 1280×800 VM: placed at x≈180 with its
  1120 px width); not changed in Run 15. Ctrl+Q does not quit it (only the ✕ does).
- **Drag-and-drop files onto the window**: opening files works via CLI arguments, `.desktop` MIME associations, and the native XDG `FileChooser` portal; drag-and-drop is not wired yet.
