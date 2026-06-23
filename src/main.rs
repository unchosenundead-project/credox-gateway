mod models;
mod handlers;

use axum::{routing::get, Router};
use sea_orm::Database;
use tower_http::cors::CorsLayer;
use tracing::{info, Level};
use handlers::scoring::{get_all_users, get_wallet_profile_html, get_wallet_scoring};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_max_level(Level::INFO).init();

    // Подключаемся строго по внутреннему DNS докер-сети
    let db_url = "postgres://credox_admin:credox_secure_pass@credox-pg:5432/credox_ledger";
    let db = Database::connect(db_url).await?;
    info!("Gateway успешно подключился к PostgreSQL.");

    let cors = CorsLayer::permissive();

    // Чистая, декларативная карта эндпоинтов
    let app = Router::new()
        .route("/api/v1/users", get(get_all_users)) 
        .route("/api/v1/scoring/:wallet", get(get_wallet_scoring))
        .route("/api/v1/scoring/html/:wallet", get(get_wallet_profile_html))
        .layer(cors)
        .with_state(db);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    info!("API Gateway запущен на порту :8080. Ожидаем запросы...");
    axum::serve(listener, app).await?;

    Ok(())
}
