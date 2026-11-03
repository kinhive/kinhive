use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let out_path = std::env::args().nth(1).ok_or_else(|| {
        anyhow::anyhow!(
            "usage: cargo run --manifest-path packages/backend/Cargo.toml --bin export-openapi -- <output-path>"
        )
    })?;

    let json = kinhive_backend::openapi_json_pretty()?;
    let path = PathBuf::from(out_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, json)?;
    Ok(())
}
