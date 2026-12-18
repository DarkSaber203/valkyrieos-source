# ValkyrieOS Media Apps workspace build and install targets.
# Designed for both direct local builds and PKGBUILD packaging (Run 2):
#   make build
#   make DESTDIR="$pkgdir" PREFIX=/usr install

PREFIX  ?= /usr/local
DESTDIR ?=
CARGO   ?= cargo
CARGO_FLAGS ?= --release

BINDIR     := $(DESTDIR)$(PREFIX)/bin
APPDIR     := $(DESTDIR)$(PREFIX)/share/applications
ICONDIR    := $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps

.PHONY: all build test install install-music install-video install-mimir install-editor install-weather install-gallery install-terminal install-docs install-ratatoskr uninstall clean

all: build

build:
	$(CARGO) build $(CARGO_FLAGS)

test:
	$(CARGO) test $(CARGO_FLAGS)

install: install-music install-video install-mimir install-editor install-weather install-gallery install-terminal install-docs install-ratatoskr

install-music:
	install -Dm755 target/release/valkyrie-music $(BINDIR)/valkyrie-music
	ln -sf valkyrie-music $(BINDIR)/bragi
	install -Dm644 valkyrie-music/data/org.valkyrieos.Music.desktop $(APPDIR)/org.valkyrieos.Music.desktop
	install -Dm644 valkyrie-music/data/org.valkyrieos.Music.svg $(ICONDIR)/org.valkyrieos.Music.svg

install-video:
	install -Dm755 target/release/valkyrie-video $(BINDIR)/valkyrie-video
	ln -sf valkyrie-video $(BINDIR)/freyja
	install -Dm644 valkyrie-video/data/org.valkyrieos.Video.desktop $(APPDIR)/org.valkyrieos.Video.desktop
	install -Dm644 valkyrie-video/data/org.valkyrieos.Video.svg $(ICONDIR)/org.valkyrieos.Video.svg

install-mimir:
	install -Dm755 target/release/valkyrie-mimir $(BINDIR)/valkyrie-mimir
	ln -sf valkyrie-mimir $(BINDIR)/mimir
	install -Dm644 valkyrie-mimir/data/org.valkyrieos.Mimir.desktop $(APPDIR)/org.valkyrieos.Mimir.desktop
	install -Dm644 valkyrie-mimir/data/org.valkyrieos.Mimir.svg $(ICONDIR)/org.valkyrieos.Mimir.svg

install-editor:
	install -Dm755 target/release/valkyrie-editor $(BINDIR)/valkyrie-editor
	ln -sf valkyrie-editor $(BINDIR)/saga
	install -Dm644 valkyrie-editor/data/org.valkyrieos.Editor.desktop $(APPDIR)/org.valkyrieos.Editor.desktop
	install -Dm644 valkyrie-editor/data/org.valkyrieos.Editor.svg $(ICONDIR)/org.valkyrieos.Editor.svg

install-weather:
	install -Dm755 target/release/valkyrie-weather $(BINDIR)/valkyrie-weather
	ln -sf valkyrie-weather $(BINDIR)/skadi
	install -Dm644 valkyrie-weather/data/org.valkyrieos.Weather.desktop $(APPDIR)/org.valkyrieos.Weather.desktop
	install -Dm644 valkyrie-weather/data/org.valkyrieos.Weather.svg $(ICONDIR)/org.valkyrieos.Weather.svg

install-gallery:
	install -Dm755 target/release/valkyrie-gallery $(BINDIR)/valkyrie-gallery
	ln -sf valkyrie-gallery $(BINDIR)/baldr
	install -Dm644 valkyrie-gallery/data/org.valkyrieos.Gallery.desktop $(APPDIR)/org.valkyrieos.Gallery.desktop
	install -Dm644 valkyrie-gallery/data/org.valkyrieos.Gallery.svg $(ICONDIR)/org.valkyrieos.Gallery.svg

install-terminal:
	install -Dm755 target/release/valkyrie-term $(BINDIR)/valkyrie-term
	ln -sf valkyrie-term $(BINDIR)/tyr
	install -Dm644 valkyrie-terminal/data/org.valkyrieos.Terminal.desktop $(APPDIR)/org.valkyrieos.Terminal.desktop
	install -Dm644 valkyrie-terminal/data/org.valkyrieos.Terminal.svg $(ICONDIR)/org.valkyrieos.Terminal.svg

install-docs:
	install -Dm755 target/release/valkyrie-docs $(BINDIR)/valkyrie-docs
	ln -sf valkyrie-docs $(BINDIR)/forseti
	install -Dm644 valkyrie-docs/data/org.valkyrieos.Docs.desktop $(APPDIR)/org.valkyrieos.Docs.desktop
	install -Dm644 valkyrie-docs/data/org.valkyrieos.Docs.svg $(ICONDIR)/org.valkyrieos.Docs.svg

install-ratatoskr:
	install -Dm755 target/release/valkyrie-ratatoskr $(BINDIR)/valkyrie-ratatoskr
	ln -sf valkyrie-ratatoskr $(BINDIR)/ratatoskr
	install -Dm644 valkyrie-ratatoskr/data/org.valkyrieos.Ratatoskr.desktop $(APPDIR)/org.valkyrieos.Ratatoskr.desktop
	install -Dm644 valkyrie-ratatoskr/data/org.valkyrieos.Ratatoskr.svg $(ICONDIR)/org.valkyrieos.Ratatoskr.svg

uninstall:
	rm -f $(BINDIR)/valkyrie-music $(BINDIR)/bragi $(BINDIR)/valkyrie-video $(BINDIR)/freyja $(BINDIR)/valkyrie-mimir $(BINDIR)/mimir $(BINDIR)/valkyrie-editor $(BINDIR)/saga $(BINDIR)/valkyrie-weather $(BINDIR)/skadi $(BINDIR)/valkyrie-gallery $(BINDIR)/baldr $(BINDIR)/valkyrie-term $(BINDIR)/tyr $(BINDIR)/valkyrie-docs $(BINDIR)/forseti $(BINDIR)/valkyrie-ratatoskr $(BINDIR)/ratatoskr
	rm -f $(APPDIR)/org.valkyrieos.Music.desktop $(APPDIR)/org.valkyrieos.Video.desktop $(APPDIR)/org.valkyrieos.Mimir.desktop $(APPDIR)/org.valkyrieos.Editor.desktop $(APPDIR)/org.valkyrieos.Weather.desktop $(APPDIR)/org.valkyrieos.Gallery.desktop $(APPDIR)/org.valkyrieos.Terminal.desktop $(APPDIR)/org.valkyrieos.Docs.desktop $(APPDIR)/org.valkyrieos.Ratatoskr.desktop
	rm -f $(ICONDIR)/org.valkyrieos.Music.svg $(ICONDIR)/org.valkyrieos.Video.svg $(ICONDIR)/org.valkyrieos.Mimir.svg $(ICONDIR)/org.valkyrieos.Editor.svg $(ICONDIR)/org.valkyrieos.Weather.svg $(ICONDIR)/org.valkyrieos.Gallery.svg $(ICONDIR)/org.valkyrieos.Terminal.svg $(ICONDIR)/org.valkyrieos.Docs.svg $(ICONDIR)/org.valkyrieos.Ratatoskr.svg

clean:
	$(CARGO) clean
