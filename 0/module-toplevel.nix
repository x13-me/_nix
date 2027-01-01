# Evaluate a single nixosModule in a minimal NixOS system and return the
# toplevel derivation. Used for smoke-building modules in packages.default.
# Mirrors the inline config in .github/scripts/build-outputs.sh.
#
# The minimal config provides just enough to evaluate: a root filesystem,
# a bootloader, and a normal user. Modules that are opt-in (lib.mkIf
# cfg.enable) evaluate to empty configs and produce a minimal toplevel.
{
  module,
  system,
  nixpkgs,
}:
(nixpkgs.lib.nixosSystem {
  inherit system;
  modules = [
    module
    {
      system.stateVersion = "26.05";
      fileSystems."/".device = "/dev/null";
      fileSystems."/".fsType = "ext4";
      boot.loader.grub.devices = [ "/dev/null" ];
      users.users.user.isNormalUser = true;
      users.users.user.group = "user";
      users.groups.user = { };
      nixpkgs.hostPlatform = system;
      security.acme.acceptTerms = true;
    }
  ];
}).config.system.build.toplevel
