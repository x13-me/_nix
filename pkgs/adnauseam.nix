# AdNauseam unpacked Chromium extension, migrated from
# x13-me/AdNauseam-nix-store.
{ pkgs, system, lib }:
let
  version = "3.29.4";
  hash = "sha256-feXZ6SHlEECIkXcRLXM11wKVpCLrcA5HG/tJpmZ/AtU=";
  adnauseam = pkgs.fetchzip {
    pname = "adnauseam";
    url = "https://github.com/dhowe/AdNauseam/releases/download/v${version}/adnauseam-${version}.chromium.zip";
    inherit version hash;
  };
in
{
  inherit adnauseam;
  default = adnauseam;
}
