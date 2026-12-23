use analysis::Analysis;
use anyhow::Result;
use tracing::debug;

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    debug!("running analysis");
    let analysis = Analysis::new("generator/Vulkan-Headers");
    debug!("running generator");
    generator::generate(
        &analysis,
        include_str!("../rules/builder.rs"),
        include_str!("../rules/wrapper.rs"),
        "ash/src/generated",
    )
}
