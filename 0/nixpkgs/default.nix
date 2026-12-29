# One module per nixpkgs pin. Each block registers the pin's flake in
# nix.registry and exposes it as an overlay attr (pkgs.unstable,
# pkgs."26.11"), so configs and shells can reach a specific release's
# package set. To move to the next release: rename the input in flake.nix,
# then update the block's three strings. During a breaking upgrade, declare
# both inputs in flake.nix and keep both blocks until the fallout is fixed,
# so the old release stays reachable at pkgs."<old>".
{
  _inputs,
  ...
}:
{
  imports = [
    (import ./release-module.nix {
      flake = _inputs."nixpkgs-26_11";
      overlayName = "26.11";
      registryName = "nixpkgs-26_11";
    })
    (import ./release-module.nix {
      flake = _inputs.nixpkgs-unstable;
      overlayName = "unstable";
      registryName = "nixpkgs-unstable";
    })
    (import ./release-module.nix {
      flake = _inputs.nixpkgs-versioned;
      overlayName = "versioned";
      registryName = "nixpkgs-versioned";
    })
  ];
}
