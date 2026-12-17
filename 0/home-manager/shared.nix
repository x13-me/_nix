{
  config,
  pkgs,
  ...
}:
{
  programs = {
    plasma = {
      workspace = {
        wallpaper = "${config.home.homeDirectory}/.local/share/wallpapers/Great-Wave-2355x1575.png";
      };
    };
  };

  # Readable name for the wallpaper picker; the active wallpaper points at
  # this symlink instead of the raw store path.
  xdg = {
    dataFile = {
      "wallpapers/Great-Wave-2355x1575.png" = {
        source = pkgs.great-wave;
      };
    };
  };
}
