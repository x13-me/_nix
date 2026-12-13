{
  lib,
  stdenv,
  kernel,
  kernelModuleMakeFlags,
}:

let
  kdir = "${kernel.dev}/lib/modules/${kernel.modDirVersion}/build";
in

stdenv.mkDerivation {
  pname = "panafan";
  version = "0.1.0";

  src = ./kmod;

  nativeBuildInputs = kernel.moduleBuildDependencies;

  # modules_install runs the kernel's cmd_sign rule (kmodigest), signing the
  # module and emitting panafan.ko.cer beside the .ko; the modules-tree
  # aggregator concatenates those certs and fails without them.
  makeFlags = kernelModuleMakeFlags ++ [
    "KDIR=${kdir}"
    "INSTALL_MOD_PATH=${placeholder "out"}"
    "INSTALL_MOD_DIR=extra"
  ];

  installTargets = [ "modules_install" ];

  installFlags = [
    "-C"
    kdir
    "M=$(PWD)"
  ];

  meta = with lib; {
    description = "Panasonic Let's Note EC power profile and fan control";
    license = licenses.gpl2Plus;
    platforms = [ "x86_64-linux" ];
  };
}
