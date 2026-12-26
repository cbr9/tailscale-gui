{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  wrapGAppsHook4,
  gtk4,
  libadwaita,
  dbus,
  glib,
  pango,
  cairo,
  gdk-pixbuf,
  graphene,
  harfbuzz,
  wl-clipboard,
  xclip,
  libnotify,
  xdg-utils,
}:

let
  sources = builtins.fromJSON (builtins.readFile ./sources.json);
  system = stdenv.hostPlatform.system;
  srcInfo =
    sources.${system}
      or (throw "Unsupported system for pre-built tailscale-gui binary: ${system}");
in
stdenv.mkDerivation {
  pname = "tailscale-gui";
  version = sources.version;

  src = fetchurl {
    url = srcInfo.url;
    hash = srcInfo.hash;
  };

  sourceRoot = ".";

  nativeBuildInputs = [
    autoPatchelfHook
    wrapGAppsHook4
  ];

  buildInputs = [
    gtk4
    libadwaita
    dbus
    glib
    pango
    cairo
    gdk-pixbuf
    graphene
    harfbuzz
    stdenv.cc.cc.lib
  ];

  dontConfigure = true;
  dontBuild = true;

  installPhase = ''
    runHook preInstall

    install -Dm755 bin/tailscale-gui "$out/bin/tailscale-gui"
    install -Dm644 share/applications/io.github.cbr9.TailscaleGui.desktop \
      "$out/share/applications/io.github.cbr9.TailscaleGui.desktop"
    install -Dm644 share/icons/hicolor/scalable/apps/io.github.cbr9.TailscaleGui.svg \
      "$out/share/icons/hicolor/scalable/apps/io.github.cbr9.TailscaleGui.svg"
    install -Dm644 lib/systemd/user/tailscale-gui.service \
      "$out/lib/systemd/user/tailscale-gui.service"

    substituteInPlace "$out/lib/systemd/user/tailscale-gui.service" \
      --replace-fail "/usr/local/bin/tailscale-gui" "$out/bin/tailscale-gui"

    runHook postInstall
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      --suffix PATH : ${
        lib.makeBinPath [
          wl-clipboard
          xclip
          libnotify
          xdg-utils
        ]
      }
    )
  '';

  meta = with lib; {
    description = "Native Linux GTK4 + Libadwaita GUI and system tray for Tailscale";
    homepage = "https://github.com/cbr9/tailscale-gui";
    license = licenses.mit;
    mainProgram = "tailscale-gui";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
    sourceProvenance = with sourceTypes; [ binaryNativeCode ];
  };
}
