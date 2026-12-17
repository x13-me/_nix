{
  _inputs,
  lib,
  ...
}:
{
  home-manager = {
    # One pkgs instance from the host; HM's own nixpkgs input stays unused.
    useGlobalPkgs = lib.mkDefault true;
    # Per-user profiles, activated by the switch instead of a separate
    # home-manager invocation.
    useUserPackages = lib.mkDefault true;
    # Existing files HM would overwrite get renamed instead of blocking the
    # switch.
    backupFileExtension = lib.mkDefault "backup";
    # Defaults applied to every home, the HM analogue of system-level
    # defaults: modules here apply to all users on every host.
    sharedModules = [
      _inputs.plasma-manager.homeModules.plasma-manager
      ./shared.nix
    ];
  };
}
