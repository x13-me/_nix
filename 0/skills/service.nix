{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.agent-skills;

  # Referenced directly so the units survive a host trimming
  # systemPackages, which otherwise ships this via common.
  skillsCli = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.skills;

  # The CLI takes one -s flag per skill, not a list.
  addSource =
    source: skills:
    "${skillsCli}/bin/skills add ${source} -g ${lib.concatMapStringsSep " " (s: "-s ${s}") skills} -y";
in
{
  options = {
    services = {
      agent-skills = {
        enable = lib.mkEnableOption "agent skills install and scheduled refresh (skills CLI, global scope)";

        user = lib.mkOption {
          type = lib.types.str;
          default = "user";
          description = "User account whose skills these are.";
        };

        sources = lib.mkOption {
          type = lib.types.attrsOf (lib.types.listOf lib.types.str);
          default = {
            "x13-me/slop" = [ "*" ];
            "anthropics/skills" = [
              "frontend-design"
              "mcp-builder"
              "skill-creator"
            ];
            "cursor/plugins" = [
              "bro"
              "cli-for-agents"
              "continual-learning"
              "control-cli"
              "control-ui"
              "deslop"
              "fix-ci"
              "fix-merge-conflicts"
              "loop-on-ci"
            ];
            "kdcokenny/opencode-workspace" = [
              "code-philosophy"
              "code-review"
              "frontend-philosophy"
              "plan-protocol"
              "plan-review"
            ];
            "mattpocock/skills" = [
              "codebase-design"
              "grill-with-docs"
              "pr"
              "prototype"
              "research"
              "retro"
              "to-spec"
              "triage"
              "wizard"
              "loop-me"
              "writing-beats"
              "writing-fragments"
              "writing-shape"
              "grill-me"
              "handoff"
              "to-questionnaire"
              "wait-what"
              "writing-for-agents"
            ];
            "openai/skills" = [
              "gh-address-comments"
              "gh-fix-ci"
              "pdf"
              "security-best-practices"
              "yeet"
            ];
          };
          description = ''
            Skill sources as `skills add` takes them (owner/repo), each
            mapped to the selection installed from that source; [ "*" ]
            means every skill in the repo. This is the desired state: the
            timer reinstalls exactly this set from each source's HEAD, so
            updates and newly declared skills both land on the next run,
            and local changes are reverted. A named skill that disappears
            upstream is skipped silently (the CLI exits 0 on no match).
          '';
        };

        updateCalendar = lib.mkOption {
          type = lib.types.str;
          default = "hourly";
          description = ''
            OnCalendar expression for the refresh timer. Persistent: a
            host that was down at the scheduled time, or has never run,
            installs at next boot.
          '';
        };

        randomizedDelaySec = lib.mkOption {
          type = lib.types.str;
          default = "30m";
          description = "RandomizedDelaySec for the refresh timer, so the fleet does not hit the GitHub API in the same minute.";
        };
      };
    };
  };

  config = lib.mkIf cfg.enable {
    # User units, not system units with User=: the CLI resolves ~/.agents
    # and gh/git auth off the user's home.
    systemd.user.services.agent-skills = {
      description = "Agent skills install (skills CLI, global scope)";
      # The CLI shells out to git to clone each source; user units get
      # only the minimal default PATH, which has no git in it.
      path = [ pkgs.git ];
      # Every source is a public repo, so the clones need no git config.
      # Both config layers rewrite https://github.com/ to git@github.com:
      # (SSH), which is fatal in a headless unit: no ssh binary on the
      # unit PATH, and SSH auth would need the FIDO2 key's touch, which
      # no timer can provide. Neutralize both for this unit only.
      environment = {
        GIT_CONFIG_GLOBAL = "/dev/null";
        GIT_CONFIG_NOSYSTEM = "1";
      };
      serviceConfig = {
        Type = "oneshot";
        ExecStart = lib.sort lib.lessThan (lib.mapAttrsToList addSource cfg.sources);
        Restart = "on-failure";
        RestartSec = 30;
        TimeoutStartSec = "15min";
      };
    };

    systemd.user.timers.agent-skills = {
      description = "Scheduled agent skills refresh";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = cfg.updateCalendar;
        Persistent = true;
        RandomizedDelaySec = cfg.randomizedDelaySec;
      };
    };

    # Keep the user manager running headless so the timer fires. Recent
    # nixpkgs requires an explicit account type whenever a user is declared;
    # use a weak default so real host configs can override it.
    users.users.${cfg.user} = {
      isNormalUser = lib.mkDefault true;
      linger = true;
    };
  };
}
