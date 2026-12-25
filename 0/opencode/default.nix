{ pkgs, ... }:
{
  imports = [ ../llm-agents ];

  environment.systemPackages = [ pkgs.llm-agents.opencode-browse ];
}
