//! Regenerates `ash-rewrite/src/generated/` from the Vulkan registry and the hand-written rules.
//!
//! The registry is the submodule `generator-rewrite/Vulkan-Headers`. The paths are relative, so
//! run the binary from the repository root:
//!
//! ```sh
//! git submodule update --init --checkout generator-rewrite/Vulkan-Headers
//! cargo run -p generator-rewrite
//! ```
//!
//! The run prints nothing unless something needs attention: the generator panics on registry
//! input it does not understand, and logs an error for a command whose outputs it could not
//! wrap. Logging is configured with `RUST_LOG`: `debug` shows the phases, `trace` every registry
//! node. See `README.md` for the update workflow.

use analysis::Analysis;
use std::io;
use tracing::debug;

fn main() -> io::Result<()> {
    tracing_subscriber::fmt::init();
    debug!("running analysis");
    let analysis = Analysis::new("generator-rewrite/Vulkan-Headers");
    debug!("running generator");
    generator_rewrite::generate(
        &analysis,
        include_str!("../rules/builder.rs"),
        include_str!("../rules/wrapper.rs"),
        "ash-rewrite/src/generated",
    )
}
