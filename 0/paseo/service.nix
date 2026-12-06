{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.paseo;

  vibe = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe;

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
  services.paseo = {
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
