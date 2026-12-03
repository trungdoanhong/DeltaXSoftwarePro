> **Patched copy for Delta X Software Pro** (from nokhwa-bindings-macos 0.2.4 on crates.io,
> Apache-2.0). Changed in `src/lib.rs`, `set_all`: the camera format and its frame rate range are
> chosen together, and an exception from the camera while setting them is caught and returned
> as an error instead of killing the thread. Used through `[patch.crates-io]` in the workspace
> `Cargo.toml`.

# nokhwa-bindings-macos
This crate is the AVFoundation bindings for the `nokhwa` crate.

It is not meant for general consumption. If you are looking for a MacOS camera capture crate, consider using `nokhwa` with feature `input-native`.

No support or API stability will be given. Subject to change at any time.
