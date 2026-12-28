// The Rust half of the stateless decision translator. build.sh compiles
// this into libtranslator.a and links it beside the C that bend emits
// from src/main.bend; translator.c is the C-effect glue that calls the
// translator_* functions declared there.
//
// Split of concerns (one-shot process, nothing persists):
//   Bend owns the CLI shape, route selection and exit policy.
//   This side owns strict JSON config/schemas, credential files, blocking
//   HTTPS with timeouts and byte caps, and every byte of process I/O.
//
// FFI rules: entry points return status integers and stage text; nothing
// panics across the C boundary (every extern body rides catch_unwind) and
// no mutex lock ever unwraps (poisoning recovers the inner value).

pub const STATUS_OK: u32 = 0;
pub const STATUS_LOCAL: u32 = 3;
pub const STATUS_UPSTREAM: u32 = 4;

pub const DECISION_ALLOW: u32 = 0;
pub const DECISION_DENY: u32 = 1;
pub const DECISION_INDETERMINATE: u32 = 2;

pub const TRANSLATOR_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod config;
pub mod credential;
pub mod failure;
pub mod upstream;

mod ffi;

#[cfg(test)]
pub(crate) mod testutil;
