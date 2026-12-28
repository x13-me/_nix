// JS-lane stubs. The translator builds only the C lane (bend main.bend -o
// decide.c, then clang); a JS run of any effect reports
// ENOSYS instead of pretending to do config, credential or HTTPS work.
function translator_unsupported() {
  io_fail(38); // ENOSYS: C-lane translator only
}
io_eff(CID(Translator.help), translator_unsupported);
io_eff(CID(Translator.default_route), translator_unsupported);
io_eff(CID(Translator.has_default), translator_unsupported);
io_eff(CID(Translator.run), translator_unsupported);
io_eff(CID(Translator.message), translator_unsupported);
io_eff(CID(Translator.status), translator_unsupported);
io_eff(CID(Translator.decision), translator_unsupported);
io_eff(CID(Translator.emit), translator_unsupported);
