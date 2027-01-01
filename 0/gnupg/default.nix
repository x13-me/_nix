# scd/apdu.c shrinks a response buffer with xtryrealloc(buf, 0) when a GET
# RESPONSE fails before any data arrived. A zero-sized realloc frees the
# buffer and returns NULL, which leaves the pointer dangling for the caller's
# cleanup free, so scdaemon aborts the second time it is freed. GnuPG 2.4.9
# and current upstream master carry the same code.
{ ... }:
{
  nixpkgs.overlays = [
    (_final: prev: {
      gnupg = prev.gnupg.overrideAttrs (old: {
        patches = (old.patches or [ ]) ++ [ ./scd-zero-length-response.patch ];
      });
    })
  ];
}
