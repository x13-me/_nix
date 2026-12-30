function translator_unsupported() {
  io_fail(38);
}
io_eff(CID(Translator.help), translator_unsupported);
io_eff(CID(Translator.default_route), translator_unsupported);
io_eff(CID(Translator.has_default), translator_unsupported);
io_eff(CID(Translator.routes), translator_unsupported);
io_eff(CID(Translator.run), translator_unsupported);
io_eff(CID(Translator.message), translator_unsupported);
io_eff(CID(Translator.status), translator_unsupported);
io_eff(CID(Translator.decision), translator_unsupported);
io_eff(CID(Translator.emit), translator_unsupported);
