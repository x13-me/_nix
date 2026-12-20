{
  _inputs,
  pkgs,
  ...
}:
{
  # Upstream now ships agent-client-protocol 1.0.0 (needed by vibe >= 3.2.1),
  # so the old callPackage interception is obsolete: replacing upstream's
  # callPackage with pkgs.callPackage dropped scope-only args such as
  # `formatelf` that the new mistralai-vibe-harness requires.
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe;
    })
  ];
}
