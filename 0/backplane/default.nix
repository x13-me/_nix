{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  # Prebuilt desktop from backplane-flake (binary repack). The desktop stays
  # prebuilt; only the hub is built from source (pkgs/backplane-hub.nix).
  backplanePackage = _inputs.backplane-flake.packages.${pkgs.stdenv.hostPlatform.system}.backplane;
  # Mechanical CAD for the hub's agents, on the session PATH and the unit PATH.
  solidcraftPackage = _inputs.solidcraft.packages.${pkgs.stdenv.hostPlatform.system}.solidcraft;
  # Mistral Vibe (vibe-acp) from the shared overlay, on the unit PATH.
  vibePackage = pkgs.mistral-vibe;
  # From-source hub, shipped by pkgs/backplane-hub.nix via the flake overlay.
  hubPackage = pkgs.backplane-hub;
  home = config.users.users.user.home;
in
{
  imports = [
    ../mistral-vibe
    ../x
  ];

  nixpkgs.overlays = [
    (final: prev: {
      backplane = backplanePackage;
    })
  ];

  # The hub runs as the desktop user, not as a dedicated system user: a single
  # hub home (~/.backplane/hub) shared with the desktop, and agent auth
  # (~/.vibe) reachable by the agents the hub spawns. Linger keeps the user
  # manager — and therefore the hub — alive while logged out.
  users.users.user.linger = true;

  systemd.user.services.backplane = {
    description = "Backplane hub (user instance)";
    wantedBy = [ "default.target" ];
    environment = {
      HOME = home;
      # Updates come from the flake, never from the hub itself.
      BACKPLANE_NO_UPDATE = "1";
    };
    serviceConfig = {
      ExecStart = "${hubPackage}/bin/backplane-hub --home ${home}/.backplane/hub --port 3787 --host 127.0.0.1 --foreground --no-tailscale";
      Restart = "on-failure";
      RestartSec = 5;
    };
    # Agents the hub spawns (vibe-acp, solidcraft) resolve through this PATH.
    path =
      (with pkgs; [
        coreutils
        findutils
        gawk
        git
        gnugrep
        gnused
        which
      ])
      ++ [
        solidcraftPackage
        vibePackage
      ];
  };

  environment.systemPackages = lib.mkIf config.x.isGraphical (
    lib.mkBefore [
      # from the overlay above
      pkgs.backplane
      solidcraftPackage
    ]
  );
}
