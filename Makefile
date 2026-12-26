PREFIX ?= /usr/local
BINDIR = $(PREFIX)/bin
DATADIR = $(PREFIX)/share

.PHONY: build release test demo install uninstall clean

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

demo:
	cargo run -- --demo

install: release
	install -Dm755 target/release/tailscale-gui "$(DESTDIR)$(BINDIR)/tailscale-gui"
	install -Dm644 packaging/io.github.cbr9.TailscaleGui.desktop "$(DESTDIR)$(DATADIR)/applications/io.github.cbr9.TailscaleGui.desktop"
	install -Dm644 packaging/io.github.cbr9.TailscaleGui.svg "$(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/io.github.cbr9.TailscaleGui.svg"
	install -Dm644 packaging/tailscale-gui.service "$(DESTDIR)$(PREFIX)/lib/systemd/user/tailscale-gui.service"

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/tailscale-gui"
	rm -f "$(DESTDIR)$(DATADIR)/applications/io.github.cbr9.TailscaleGui.desktop"
	rm -f "$(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/io.github.cbr9.TailscaleGui.svg"
	rm -f "$(DESTDIR)$(PREFIX)/lib/systemd/user/tailscale-gui.service"

clean:
	cargo clean
