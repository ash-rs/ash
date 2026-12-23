# ash analysis

This is a general purpose crate for working with the Vulkan API registry.

To run the analysis, call `Analysis::new`. This kicks off the following process:

- First, `vk.xml` (and `video.xml`) is parsed in the `xml` module.
It doesn't only map the XML to Rust structs, but also deeply parses everything in it,
including C declarations, C expressions, and depends expressions.
  - There's also a `platform-types.xml` file in the `src/` folder, which we maintain.
    It provides definitions of all "external" types referenced by the Vulkan API.
- Next, the `item` module runs a pass on top of this, determining the Vulkan version or extension
each item is required by (i.e. it belongs to). Some intra-item analysis passes are ran here,
everything is unified, and collected into one definite list for each item,
that can be indexed by the item name.
- Finally, some inter-item analysis passes, such as lifetime propagation, are ran at the end.

The analysis output can theoretically be used to do whatever. It's main use is, of course,
in the generation of the ash Rust Vulkan bindings.
The `rust` module (exposed through the `rust` feature, which is enabled by default)
helps bridge the gap between this crate and Rust code generators.

You are welcome to use this crate to make automations for Vulkan boilerplate,
or to write Vulkan bindings for other programming languages.

There's an `dump` example, which is also very helpful for debugging this crate.
