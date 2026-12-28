# Hokusai, Under the Wave off Kanagawa (ca. 1830-32), public domain.
# Scan: Harvard Art Museums 1916.685, object 210190.
#
# images.harvardartmuseums.org 403s plain fetches; any page on the main
# site mints the CloudFront cookie it wants, so the scan derivation visits
# the object page first. The fetched bytes are pinned by hash.
{
  pkgs,
  system,
  lib,
}:
let
  width = 2355;
  height = 1575;

  objectPage = "https://harvardartmuseums.org/collections/object/210190";
  scanUrl = "https://images.harvardartmuseums.org/urn-3:HUAM:783707:IMAGE/full/full/0/default.jpg";

  scan = pkgs.stdenv.mkDerivation {
    name = "hokusai-great-wave-harvard-1916.685.jpg";

    nativeBuildInputs = [ pkgs.curl ];

    buildCommand = ''
      curl --cacert ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt \
        -fsSL -c "$PWD/cookies" -o /dev/null "${objectPage}"
      curl --cacert ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt \
        -fsSL -b "$PWD/cookies" -o "$out" "${scanUrl}"
    '';

    outputHashMode = "flat";
    outputHash = "sha256-/2st/bHxBH/EBIQsQL6n5hgvAuTN0VNP7LwQKaJghyE=";
  };

  # Crop corners in the scan, TL TR BR BL, onto the output rectangle.
  quad = "41.44,19.17 0,0 2526.60,37.30 ${toString width},0 2521.22,1698.43 ${toString width},${toString height} 33.80,1692.91 0,${toString height}";

  # y = slope*x + constant; IM takes the slope first, constant normalized 0..1.
  gradeR = "0.99865,0.000427";
  gradeG = "0.99653,0.001804";
  gradeB = "0.99111,0.003329";
in
{
  great-wave = pkgs.stdenv.mkDerivation {
    name = "Great-Wave-2355x1575.png";

    nativeBuildInputs = [ pkgs.imagemagick ];

    dontUnpack = true;

    installPhase = ''
      runHook preInstall
      magick ${scan} \
        -distort Perspective "${quad}" \
        -crop ${toString width}x${toString height}+0+0 +repage \
        -channel R -function Polynomial ${gradeR} \
        -channel G -function Polynomial ${gradeG} \
        -channel B -function Polynomial ${gradeB} \
        "$out"
      runHook postInstall
    '';

    meta = {
      description = "The Great Wave off Kanagawa, Harvard 1916.685 impression";
      homepage = "https://harvardartmuseums.org/collections/object/210190";
      license = lib.licenses.publicDomain;
      platforms = [
        "x86_64-linux"
        "aarch64-linux"
      ];
    };
  };
}
