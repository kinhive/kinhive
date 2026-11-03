#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kinhive_backend::run().await
}
