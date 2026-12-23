# ash generator

Generates the ash Vulkan bindings. To run, do `cargo run -p generator` in this repository.

The generation is done using the output of the analysis crate,
as well as `rules/builder.rs` and `rules/wrapper.rs` for special cases
where the information in the XML is not sufficient for automatic generation,
we want to adjust the API, or the generator needs help in some way.

Generally though, everything that can be generated, should be generated.
Special cases shall be kept at a minimum. Less stuff to maintain, less stuff that can go stale,
and complete coverage on Vulkan updates automatically.

Logging is done through `tracing`/`tracing-subscriber`, which means you can set `RUST_LOG=debug`,
or e.g. `RUST_LOG=generator::loader=trace` for debugging purposes.
