{
  _inputs,
  pkgs,
  ...
}:
let
  # numtide now pins acp 1.0.0, so the old "swap the vendored acp" override is
  # obsolete. Worse, it replaced their scoped callPackage with pkgs.callPackage,
  # which cannot supply newer build inputs such as `formatelf`, breaking the
  # nixosModules.default smoke build. Use their package unmodified.
  vibe = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe;
in
{
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = vibe;
    })
  ];
}
