{
  config,
  lib,
  pkgs,
  utils,
  ...
}:

let
  cfg = config.services.ghostty;
  serviceName = "ghostty-${cfg.graphicalVt.vt}";
in
{
  options.services.ghostty = {
    enable = lib.mkEnableOption "Ghostty user configuration";

    font = {
      family = lib.mkOption {
        type = lib.types.str;
        default = "Hack Nerd Font";
        description = "Font family written to Ghostty's `font-family` setting. Set it together with `font.package`.";
      };

      package = lib.mkOption {
        type = lib.types.package;
        default = pkgs.nerd-fonts.hack;
        defaultText = lib.literalExpression "pkgs.nerd-fonts.hack";
        description = "Font package installed through `fonts.packages` when Ghostty is enabled.";
      };
    };

    graphicalVt = {
      enable = lib.mkEnableOption "a Cage-backed Ghostty graphical virtual terminal";

      package = lib.mkOption {
        type = lib.types.package;
        default = pkgs.cage;
        defaultText = lib.literalExpression "pkgs.cage";
        description = "Cage package used to host the graphical VT.";
      };

      vt = lib.mkOption {
        type = lib.types.strMatching "^tty[0-9]+$";
        default = "tty3";
        description = "VT device name without `/dev/` on which Cage and Ghostty run.";
      };
    };

    installBatSyntax = lib.mkEnableOption "Ghostty syntax for bat, including Home Manager's bat module";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.ghostty;
      defaultText = lib.literalExpression "pkgs.ghostty";
      description = "Ghostty package to install and run.";
    };

    user = lib.mkOption {
      type = lib.types.str;
      default = "user";
      description = "User account whose Home Manager configuration and graphical VT session are managed.";
    };
  };

  config = lib.mkMerge [
    {
      assertions = [
        {
          assertion = !cfg.graphicalVt.enable || cfg.enable;
          message = "services.ghostty.graphicalVt.enable requires services.ghostty.enable.";
        }
      ];
    }
    (lib.mkIf cfg.enable {
      assertions = [
        {
          assertion = builtins.hasAttr cfg.user config.users.users;
          message = "services.ghostty.user must name an existing users.users entry.";
        }
      ];

      fonts.packages = [ cfg.font.package ];

      home-manager.users.${cfg.user}.programs = {
        bat.enable = lib.mkIf cfg.installBatSyntax true;
        ghostty = {
          enable = true;
          inherit (cfg) installBatSyntax package;
          settings = {
            font-family = cfg.font.family;
            quick-terminal-autohide = true;
            quick-terminal-position = "top";
          };
          systemd.enable = true;
        };
      };
    })
    (lib.mkIf (cfg.enable && cfg.graphicalVt.enable) {
      security = {
        pam.services.${serviceName} = {
          rules = {
            account = utils.pam.autoOrderRules [
              {
                control = "required";
                modulePath = config.security.pam.pam_unixModulePath;
                name = "unix";
              }
            ];
            auth = utils.pam.autoOrderRules [
              {
                control = "required";
                modulePath = config.security.pam.pam_unixModulePath;
                name = "unix";
                settings.nullok = true;
              }
            ];
            session = utils.pam.autoOrderRules [
              {
                control = "required";
                modulePath = config.security.pam.pam_unixModulePath;
                name = "unix";
              }
              {
                control = "required";
                modulePath = "${config.security.pam.package}/lib/security/pam_env.so";
                name = "env";
                settings = {
                  conffile = "/etc/pam/environment";
                  readenv = 0;
                };
              }
              {
                control = "required";
                modulePath = "${config.systemd.package}/lib/security/pam_systemd.so";
                name = "systemd";
              }
            ];
          };
          useDefaultRules = false;
        };
        polkit.enable = true;
      };

      # Logind starts this unit through the instance-specific autovt alias. Other
      # VTs keep their getty services.
      systemd.services.${serviceName} = {
        after = [
          "systemd-logind.service"
          "systemd-user-sessions.service"
        ];
        aliases = [ "autovt@${cfg.graphicalVt.vt}.service" ];
        conflicts = [ "getty@${cfg.graphicalVt.vt}.service" ];
        description = "Ghostty graphical console on ${cfg.graphicalVt.vt}";
        restartIfChanged = false;
        serviceConfig = {
          # Isolate this process from any Ghostty instance running in the desktop
          # session while reading the same Home Manager configuration.
          ExecStart = "${cfg.graphicalVt.package}/bin/cage -s -- ${cfg.package}/bin/ghostty --gtk-single-instance=false";
          IgnoreSIGPIPE = "no";
          PAMName = serviceName;
          StandardError = "journal";
          StandardInput = "tty-fail";
          StandardOutput = "journal";
          TTYPath = "/dev/${cfg.graphicalVt.vt}";
          TTYReset = "yes";
          TTYVHangup = "yes";
          TTYVTDisallocate = "yes";
          User = cfg.user;
          UtmpIdentifier = "%n";
          UtmpMode = "user";
        };
        unitConfig.ConditionPathExists = "/dev/${cfg.graphicalVt.vt}";
        wants = [ "systemd-logind.service" ];
      };
    })
  ];
}
