//! Binario `notiasis`. Toda la lógica está en la biblioteca `app` (así las pruebas de integración usan
//! el enrutador real).

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    app::principal().await
}
