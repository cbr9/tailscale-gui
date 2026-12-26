{
  description = "Native Linux GTK4 + Libadwaita GUI and system tray for Tailscale";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          tailscale-gui-bin = pkgs.callPackage ./nix/package-bin.nix { };
          tailscale-gui-src = pkgs.rustPlatform.buildRustPackage {
            pname = "tailscale-gui";
            version = (builtins.fromJSON (builtins.readFile ./nix/sources.json)).version;
            src = ./.;
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = with pkgs; [
              pkg-config
              wrapGAppsHook4
            ];
            buildInputs = with pkgs; [
              gtk4
              libadwaita
              dbus
            ];
            postInstall = ''
              install -Dm644 packaging/io.github.cbr9.TailscaleGui.desktop \
                "$out/share/applications/io.github.cbr9.TailscaleGui.desktop"
              install -Dm644 packaging/io.github.cbr9.TailscaleGui.svg \
                "$out/share/icons/hicolor/scalable/apps/io.github.cbr9.TailscaleGui.svg"
              install -Dm644 packaging/tailscale-gui.service \
                "$out/lib/systemd/user/tailscale-gui.service"
              substituteInPlace "$out/lib/systemd/user/tailscale-gui.service" \
                --replace-fail "/usr/local/bin/tailscale-gui" "$out/bin/tailscale-gui"
            '';
            preFixup = ''
              gappsWrapperArgs+=(
                --suffix PATH : ${
                  pkgs.lib.makeBinPath (
                    with pkgs;
                    [
                      wl-clipboard
                      xclip
                      libnotify
                      xdg-utils
                    ]
                  )
                }
              )
            '';
            meta.mainProgram = "tailscale-gui";
          };
        in
        {
          default = tailscale-gui-bin;
          inherit tailscale-gui-bin tailscale-gui-src;
        }
      );

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/tailscale-gui";
        };
      });

      overlays.default = final: _prev: {
        tailscale-gui = self.packages.${final.stdenv.hostPlatform.system}.default;
      };

      homeManagerModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        let
          cfg = config.services.tailscale-gui;
        in
        {
          options.services.tailscale-gui = {
            enable = lib.mkEnableOption "Tailscale GTK4 GUI and system tray";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
              description = "The tailscale-gui package to use (defaults to pre-built binary).";
            };
            startMinimized = lib.mkOption {
              type = lib.types.bool;
              default = true;
              description = "Start minimized to the system tray.";
            };
          };

          config = lib.mkIf cfg.enable {
            home.packages = [ cfg.package ];

            systemd.user.services.tailscale-gui = {
              Unit = {
                Description = "Tailscale GUI and System Tray";
                After = [ "graphical-session.target" ];
                PartOf = [ "graphical-session.target" ];
              };
              Service = {
                ExecStart = "${lib.getExe cfg.package}${lib.optionalString cfg.startMinimized " --minimized"}";
                Restart = "on-failure";
                RestartSec = 3;
              };
              Install = {
                WantedBy = [ "graphical-session.target" ];
              };
            };
          };
        };

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            pkg-config
          ];
          buildInputs = with pkgs; [
            gtk4
            libadwaita
            dbus
          ];
        };
      });
    };
}
