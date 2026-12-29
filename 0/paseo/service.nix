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
  # The upstream fix, applied until it lands. The heap bump is for arm64:
  # V8 without pointer compression outgrows node's default on cregg.
  withPatches =
    pkg:
    pkg.overrideAttrs (old: {
      preBuild = "npm run postinstall\n" + (old.preBuild or "");
      NODE_OPTIONS = "--max-old-space-size=6144";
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

      pluginsEnabled = true;
      plugins.auto-mode = {
        source = "directory";
        path = "${pkgs.auto-mode}";
        enabled = true;
      };

      version = 1;
    };

    user = lib.mkDefault "user";
  };

  environment.etc."decide/routes.json" = lib.mkIf cfg.enable {
    text = builtins.readFile ./decide-routes.json;
  };

  # Seed the Auto Mode plugin settings document. A v2 document written by the
  # settings screen is preserved; missing, legacy v1, or non-v2 documents are
  # replaced with the Nix seed.
  system.activationScripts.autoModeSettings = lib.mkIf cfg.enable {
    deps = [ "users" ];
    text = ''
      ${pkgs.coreutils}/bin/install -d -m 0700 -o ${cfg.user} -g ${cfg.group} /home/${cfg.user}/.config/decide
      ${pkgs.coreutils}/bin/install -d -m 0700 -o ${cfg.user} -g ${cfg.group} ${cfg.dataDir}/plugin-settings/auto-mode
      if [ ! -e ${cfg.dataDir}/plugin-settings/auto-mode/auto-mode.json ] \
        || ! ${pkgs.gnugrep}/bin/grep -Eq '"version"[[:space:]]*:[[:space:]]*2' ${cfg.dataDir}/plugin-settings/auto-mode/auto-mode.json; then
        ${pkgs.coreutils}/bin/install -m 0600 -o ${cfg.user} -g ${cfg.group} ${./auto-mode-settings.json} ${cfg.dataDir}/plugin-settings/auto-mode/auto-mode.json
      fi
    '';
  };

  # The upstream module merges its `environment` option into the unit env
  # with an attrset union, which strips priority markers, so a forced PATH
  # has to be set on the unit itself.
  systemd.services.paseo.environment.PATH = lib.mkForce daemonPath;
}
