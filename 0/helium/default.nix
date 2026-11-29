{
  config,
  lib,
  pkgs,
  ...
}:
{
  imports = [
    ../adnauseam
    ../x
  ];

  environment = {
    systemPackages = lib.mkIf config.x.isGraphical (
      lib.mkBefore [
        # from the shipped-packages overlay (nixosModules.overlay)
        pkgs.helium-tarball
      ]
    );
  };
}
