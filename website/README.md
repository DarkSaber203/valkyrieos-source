# valkyrieos.org

The public website: plain HTML, CSS and JavaScript. There is no build step and nothing loads from other servers.

| File | What it is |
|---|---|
| `index.html` | Home: the desktop, apps, themes, shortcuts, gaming, parts, privacy, status, questions |
| `apps.html` | Every app in detail |
| `guide.html` | Requirements, installing, all shortcuts, troubleshooting |
| `ai.html` | How AI was used, and what that means |
| `404.html` | Page not found (set it as the host's error page) |
| `css/site.css`, `js/site.js` | Shared styles; taskbar, themes, pickers, keyboard and the WebGL sky |
| `img/`, `icons/`, `fonts/` | Screenshots from a virtual machine, app icons, self-hosted fonts with their licences |

Look at it locally: `python3 -m http.server 8000 -d website`, then open <http://localhost:8000>.

Hosting: the site is live at <https://valkyrieos.org>. The owner uploads this folder by hand; pushing to GitHub does not
change the site. If the live pages were edited somewhere else, copy them back here first, or the next upload undoes them.

## Keep it true
- The taskbar, menus and footer are repeated in every page; change them in all five.
- Shortcuts come from `odin-wm/src/binds.rs` and live in the `binds-data` block of `index.html` and the table in `guide.html`.
- Themes and accents come from `valkyrie-core/src/theme.rs`. The site's crimson is slightly lighter for contrast.
- "What works today" and "How big, how fast" go out of date: check them against `AGENTS.md` and the READMEs.
- When there is a download: `tools/release-iso.sh ISO ADDRESS` (see its first lines) signs the ISO and changes the pages that
  say there is none.

Checked on 2026-12-15 in headless Chrome at 1440 and 390 px, in the Aurora, Light and High contrast themes. Not tried: Firefox,
Safari, a real phone or a screen reader.
