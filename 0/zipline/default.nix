# Zipline — ShareX-style image/video upload server (diced/zipline).
# Fleetwide defaults, all mkDefault; a host opts in with services.zipline.enable.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.zipline;
in
{
  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = (cfg.settings ? CORE_SECRET) || cfg.environmentFiles != [ ];
        message = "services.zipline: CORE_SECRET must be set via settings or environmentFiles";
      }
    ];

    services.zipline = {
      # 26.05 ships 4.7.0, marked insecure (CVE-2026-126932..126935, fixed
      # upstream in 4.8.0). Take the fixed build from unstable until stable
      # carries it; the guard flips back on its own once it does.
      package = lib.mkDefault (
        if lib.versionAtLeast pkgs.zipline.version "4.8.0" then
          pkgs.zipline
        else
          (pkgs.unstable.zipline or pkgs.zipline)
      );

      settings = {
        # TLS terminates at the local nginx in front.
        CORE_RETURN_HTTPS_URLS = lib.mkDefault "true";
        CORE_TRUST_PROXY = lib.mkDefault "true";
        CORE_TRUSTED_PROXIES = lib.mkDefault "127.0.0.1,::1";

        # Closed instance: accounts only via Discord OAuth (allow-listed
        # IDs, managed in the dashboard) or admin-generated invites.
        FEATURES_USER_REGISTRATION = lib.mkDefault "false";
        FEATURES_OAUTH_REGISTRATION = lib.mkDefault "true";
        INVITES_ENABLED = lib.mkDefault "true";

        # Chunked dashboard uploads so large videos clear per-request
        # body limits at the proxy (nginx still needs client_max_body_size).
        CHUNKS_ENABLED = lib.mkDefault "true";
        CHUNKS_MAX = lib.mkDefault "95mb";
        CHUNKS_SIZE = lib.mkDefault "25mb";

        # Video is the main use; lift the default 100mb cap.
        FILES_MAX_FILE_SIZE = lib.mkDefault "512mb";
      };

      # CORE_SECRET lives here, hand-placed 0400 root like the rest of
      # /etc/x13.me. A missing file fails the unit at start, by design.
      environmentFiles = lib.mkDefault [ "/etc/x13.me/zipline.env" ];
    };

    # Video thumbnails shell out to ffmpeg, which the upstream unit
    # doesn't put on the service's PATH.
    systemd.services.zipline.path = [ pkgs.ffmpeg-headless ];
  };
}
