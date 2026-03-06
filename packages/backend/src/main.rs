#[tokio::main]
async fn main() -> anyhow::Result<()> {
    backend_rs::run().await
}
