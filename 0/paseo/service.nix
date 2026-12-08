{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.paseo;

  # Fixed acp (see ../mistral-vibe); the overlay attr carries the derivation.
  vibe = pkgs.mistral-vibe;

  # The upstream nix builds skip dependency patches: --ignore-scripts and no
  # postinstall in buildPhase, so the renderer's SheetHostScope gets an
  # undefined provider and crashes with React #130 (getpaseo/paseo#7673).
  # The upstream fix, applied until it lands.
  withPatches =
    pkg:
    pkg.overrideAttrs (old: {
      preBuild = "npm run postinstall\n" + (old.preBuild or "");
    });

  daemonPackage = withPatches _inputs.paseo.packages.${pkgs.stdenv.hostPlatform.system}.default;

  daemonPath = lib.concatStringsSep ":" [
    "/home/${cfg.user}/.bun/bin"
    "/home/${cfg.user}/.local/bin"
    "/home/${cfg.user}/.nix-profile/bin"
    "/home/${cfg.user}/.local/state/nix/profile/bin"
    "/etc/profiles/per-user/${cfg.user}/bin"
    "/run/current-system/sw/bin"
    "/run/wrappers/bin"
    "/nix/var/nix/profiles/default/bin"
  ];
in
{
  # mistral-vibe (used for the ACP provider below) depends on textual-speedups,
  # whose license is unfree; allow it so evaluation of the module doesn't fail.
  nixpkgs.config.allowUnfree = true;

  services.paseo = {
    # 500 beats the upstream flake's mkDefault (1000) while a plain host
    # assignment (100) still wins.
    package = lib.mkOverride 500 daemonPackage;
    group = lib.mkDefault "users";
    inheritUserEnvironment = lib.mkDefault false;

    settings = lib.mkDefault {
      # OpenCode needs no settings: Paseo reads its live model catalog through
      # the real CLI, so free models pass through verbatim, and it reuses the
      # shared v2 server registered by services.opencode.
      agents.providers.mistral-vibe = {
        command = [ (lib.getExe' vibe "vibe-acp") ];
        extends = "acp";
        label = "Mistral Vibe";
      };

      # New Paseo homes default the relay to off; iOS pairs through it.
      daemon.relay.enabled = true;

      version = 1;
    };

    user = lib.mkDefault "user";
  };

  # The upstream module merges its `environment` option into the unit env
  # with an attrset union, which strips priority markers, so a forced PATH
  # has to be set on the unit itself.
  systemd.services.paseo.environment.PATH = lib.mkForce daemonPath;
}
