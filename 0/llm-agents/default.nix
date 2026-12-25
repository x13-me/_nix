{ _inputs, ... }:
{
  # Build these packages against the consumer's pkgset, not numtide's pin.
  nixpkgs.overlays = [
    _inputs.numtide-llm-agents.overlays.shared-nixpkgs
  ];
}
