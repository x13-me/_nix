# hardware.panafan - Panasonic Let's Note EC power profile and fan control.
# Driver, package, and module live together here; the package is callPackaged
# against the host kernel at eval time.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.hardware.panafan;
  panafan = config.boot.kernelPackages.callPackage ./package.nix { };

  # TFN2 is advertised by DPTF (P056 == 1) and registers a cooling device,
  # but writes to its EC channel do nothing on this hardware - measured.
  # Resolve it by type rather than by instance suffix: ACPI instance
  # numbering follows enumeration order, and hardcoding an index is the bug
  # that made the reference probe.sh report Processor state as fan speed.
  unbindDeadFan = pkgs.writeShellScript "panafan-unbind-dead-fan" ''
    set -eu
    for d in /sys/class/thermal/cooling_device*; do
      [ -r "$d/type" ] || continue
      [ "$(cat "$d/type")" = "TFN2" ] || continue
      dev=$(basename "$(readlink -f "$d/device")")
      if [ -e "/sys/bus/platform/drivers/acpi-fan/$dev" ]; then
        echo "$dev" > /sys/bus/platform/drivers/acpi-fan/unbind
        echo "panafan: unbound dead fan channel $dev"
      fi
    done
  '';
in
{
  options.hardware.panafan = {
    enable = lib.mkEnableOption "Panasonic Let's Note EC power profile and fan control";

    maskThermald = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Disable thermald. It also manipulates DPTF and cooling devices and
        will fight this driver. Nothing is lost by disabling it on this
        hardware: the EC governs thermals in firmware and no thermal zone
        binds a cooling device.
      '';
    };

    hideDeadFan = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Unbind the TFN2 cooling device from acpi-fan. The firmware
        advertises a second fan channel that does not respond to writes,
        so the cooling device it creates is a control that does nothing.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    boot.extraModulePackages = [ panafan ];
    boot.kernelModules = [ "panafan" ];

    services.thermald.enable = lib.mkIf cfg.maskThermald (lib.mkForce false);

    systemd.services.panafan-unbind-dead-fan = lib.mkIf cfg.hideDeadFan {
      description = "Unbind the non-functional Panasonic fan channel";
      wantedBy = [ "multi-user.target" ];
      after = [ "systemd-modules-load.service" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStart = unbindDeadFan;
      };
    };

    assertions = [
      {
        assertion = config.services.power-profiles-daemon.enable || config.services.tuned.enable;
        message = ''
          hardware.panafan registers a platform_profile handler but
          nothing consumes it. Enable services.power-profiles-daemon or
          services.tuned.
        '';
      }
    ];
  };
}
