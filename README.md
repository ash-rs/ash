# ash

Vulkan graphics and compute API bindings for Rust.

[![crates.io version](https://img.shields.io/crates/v/ash.svg)](https://crates.io/crates/ash)
[![Documentation](https://docs.rs/ash/badge.svg)](https://docs.rs/ash)
[![License: Apache 2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE-APACHE)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/rustc-1.88.0+-ab6000.svg)](https://blog.rust-lang.org/2025/06/26/Rust-1.88.0/)

## Usage

[The example](https://github.com/ash-rs/ash/blob/master/ash/examples/basic.rs)
illustrates ash's conventions, particularly around function pointer loading and extensions.
ash documentation is not intended to teach Vulkan from scratch; those new to the API should refer to
https://vulkan.org/learn. Material for other programming languages is readily applicable.

## About

This is based on the popular [ash](https://crates.io/crates/ash) Vulkan bindings crate.
Take a look at [CHANGELOG.md](https://github.com/ash-rs/ash/blob/master/CHANGELOG.md)
if you are looking to migrate. Breaking changes are kept to a minimum on purpose. The generator
has been significantly improved, and rewritten from the ground up to allow for easier maintenance.

## License

Licensed under any of

 * Apache License, Version 2.0, ([LICENSE-APACHE](LICENSE-APACHE) or
   http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
double licensed as above, without any additional terms or conditions.
