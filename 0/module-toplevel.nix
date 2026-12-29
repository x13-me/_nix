# Evaluate a single nixosModule in a minimal NixOS system and return the
# toplevel derivation. Used for smoke-building modules in packages.default.
# Shared with .github/scripts/build-outputs.sh for module smoke builds.
#
# The minimal config provides just enough to evaluate: a root filesystem,
# a bootloader, a normal user, and dummy host networking/ACME settings for
# modules whose nginx proxies derive their vhost from networking.fqdn and
# enable ACME. Modules that are opt-in (lib.mkIf cfg.enable) evaluate to
# empty configs and produce a minimal toplevel.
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
      networking.fqdn = "nixos.example.com";
      security.acme.acceptTerms = true;
      security.acme.defaults.webroot = "/var/lib/acme/acme-challenge";
    }
  ];
}).config.system.build.toplevel
