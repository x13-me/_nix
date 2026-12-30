{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  # Prebuilt Backplane (desktop and hub), repacked by pkgs/backplane/default.nix and
  # exposed as pkgs.backplane through the flake overlay.
  backplanePackage = pkgs.backplane;
  # Mechanical CAD for the hub's agents, on the session PATH and the unit PATH.
  solidcraftPackage = _inputs.solidcraft.packages.${pkgs.stdenv.hostPlatform.system}.solidcraft;
  # Mistral Vibe (vibe-acp) from the shared overlay, on the unit PATH.
  vibePackage = pkgs.mistral-vibe;
  # Grok-impersonating adapter that puts Vibe behind the upstream grok driver.
  adapterPackage = pkgs.backplane-grok-adapter;
  inherit (config.users.users.user) home;
in
{
  imports = [
    ../mistral-vibe
    ../x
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
      # The backplane-serve wrapper prepends --home/--port from these.
      BACKPLANE_HOME = "${home}/.backplane/hub";
      BACKPLANE_PORT = "3787";
    };
    serviceConfig = {
      ExecStart = "${backplanePackage}/bin/backplane-serve --host 127.0.0.1 --foreground --no-tailscale";
      Restart = "on-failure";
      RestartSec = 5;
    };
    # Agents the hub spawns (vibe-acp, the grok adapter, solidcraft) resolve
    # through this PATH.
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
        adapterPackage
        solidcraftPackage
        vibePackage
      ];
  };

  environment.systemPackages = lib.mkIf config.x.isGraphical (
    lib.mkBefore [
      backplanePackage
      solidcraftPackage
    ]
  );
}
