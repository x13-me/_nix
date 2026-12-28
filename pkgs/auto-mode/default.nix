# Paseo Auto Mode plugin runtime snapshot. Paseo's plugin loader compiles the
# TypeScript at load time and supplies the host modules (@getpaseo/plugin*,
# zod, react, react-native, @tanstack/react-query), so no npm install is
# needed at runtime.
{
  pkgs,
  system,
  lib,
}:
let
  # Keep tests, validation reports and lockfile out of the plugin store path;
  # changing them must not change the deployed package.
  source = builtins.filterSource (
    path: _type:
    let
      rel = lib.removePrefix (toString ./.) (toString path);
    in
    !(
      rel == "/auto-mode-validation"
      || lib.hasPrefix "/auto-mode-validation/" rel
      || rel == "/tests"
      || lib.hasPrefix "/tests/" rel
      || rel == "/default.nix"
      || rel == "/HANDOVER.md"
      || rel == "/OVERVIEW.md"
      || rel == "/.gitignore"
      || rel == "/package-lock.json"
    )
  ) ./.;
in
{
  auto-mode = pkgs.runCommand "auto-mode-0.0.0" { } ''
    mkdir -p $out
    cp ${source}/paseo-plugin.json $out/
    cp ${source}/package.json $out/
    cp ${source}/tsconfig.json $out/
    cp ${source}/index.server.ts $out/
    cp ${source}/index.client.tsx $out/
    cp -r ${source}/client $out/client
    cp -r ${source}/server $out/server
    cp -r ${source}/shared $out/shared
  '';
}
