// Было (возможно, пропустили score):
// use entities::{conn, tx};

// СТАЛО (Явно подключаем модуль score):
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use sea_orm::{
    ColumnTrait, Database, DatabaseConnection, EntityTrait, QueryFilter, entity::prelude::*,
};
use serde::Serialize;
use tower_http::cors::{Any, CorsLayer};
use tracing::{Level, info};
pub mod score {
    use super::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, serde::Serialize)]
    #[sea_orm(table_name = "user_scores")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub wallet_address: String,
        pub base_score: i32,
        pub graph_penalty: i32,
        pub final_score: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

// Изолированные сущности SeaORM для чтения из общей базы
pub mod transactions {
    use super::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize)]
    #[sea_orm(table_name = "transactions")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub tx_signature: String,
        pub wallet_address: String,
        pub counterparty: String,
        pub tx_type: String,
        pub amount_lamports: i64,
        pub block_time: i64,
        pub slot: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod user_connections {
    use super::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize)]
    #[sea_orm(table_name = "user_connections")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub source_wallet: String,
        pub destination_wallet: String,
        pub total_volume_lamports: i64,
        pub connection_risk_weight: f32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

// Структура ответа для фронтенда
#[derive(Serialize)]
pub struct WalletScoreResponse {
    pub wallet_address: String,
    pub base_score: i32,
    pub graph_penalty: i32,
    pub final_score: i32,
    pub total_income_sol: f64,
    pub total_gambling_sol: f64,
    pub risk_connections: Vec<user_connections::Model>,
    pub total_transactions_count: usize,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_max_level(Level::INFO).init();

    // Подключаемся к нашей Postgres
    let db_url = "postgres://credox_admin:credox_secure_pass@localhost:5432/credox_ledger";
    let db = Database::connect(db_url).await?;
    info!("Gateway успешно подключился к PostgreSQL.");

    let cors = CorsLayer::permissive();

    // Описываем роуты
    let app = Router::new()
    .route("/api/v1/users", get(get_all_users)) 
        .route("/api/v1/scoring/:wallet", get(get_wallet_scoring))
        .layer(cors)
        .with_state(db);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    info!("API Gateway запущен на порту :8080. Ожидаем запросы...");
    axum::serve(listener, app).await?;

    Ok(())
}

// Хэндлер обработки запроса скоринга
async fn get_wallet_scoring(
    Path(wallet): Path<String>,
    State(db): State<DatabaseConnection>,
) -> impl IntoResponse {
    info!("Получен запрос скоринга для кошелька: {}", wallet);

    // 1. Вытягиваем все транзакции данного кошелька
    let txs = match transactions::Entity::find()
        .filter(transactions::Column::WalletAddress.eq(&wallet))
        .all(&db)
        .await
    {
        Ok(t) => t,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Ошибка БД").into_response(),
    };

    // Если транзакций нет, проверим, может это системный вольт или пустой юзер
    if txs.is_empty() {
        // Проверим, шлет ли этот кошелек кому-то деньги по графу
        let conns = user_connections::Entity::find()
            .filter(user_connections::Column::SourceWallet.eq(&wallet))
            .all(&db)
            .await
            .unwrap_or_default();

        if conns.is_empty() {
            return (StatusCode::NOT_FOUND, "Кошелек не найден в леджере").into_response();
        }
    }

    // 2. Рассчитываем метрики поведения на лету
    let mut total_income_lamports = 0i64;
    let mut total_gambling_lamports = 0i64;

    for tx in &txs {
        if tx.tx_type == "INCOME" || tx.tx_type == "DEPOSIT" {
            total_income_lamports += tx.amount_lamports;
        } else if tx.tx_type == "GAMBLING" {
            total_gambling_lamports += tx.amount_lamports;
        }
    }

    let mut base_score = 750;
    if total_income_lamports > 0 {
        let ratio = (total_gambling_lamports as f64) / (total_income_lamports as f64);
        if ratio > 0.5 {
            base_score -= 400;
        }
    } else if total_gambling_lamports > 0 {
        base_score -= 450;
    }

    // 3. Вытягиваем ребра графа рисков (кому этот кошелек шлет деньги)
    let conns = user_connections::Entity::find()
        .filter(user_connections::Column::SourceWallet.eq(&wallet))
        .all(&db)
        .await
        .unwrap_or_default();

    // Для простоты шлюза: если есть хоть одна связь в нашей MVP базе (а там лежат только связи с лудоманами),
    // применяем штраф графового заражения
    let mut graph_penalty = 0;
    if !conns.is_empty() {
        graph_penalty = 180;
    }

    let final_score = base_score - graph_penalty;

    // Переводим лампорты в SOL для красивого отображения на фронте (1 SOL = 10^9 Lamports)
    let total_income_sol = total_income_lamports as f64 / 1_000_000_000.0;
    let total_gambling_sol = total_gambling_lamports as f64 / 1_000_000_000.0;

    let response = WalletScoreResponse {
        wallet_address: wallet,
        base_score,
        graph_penalty,
        final_score,
        total_income_sol,
        total_gambling_sol,
        risk_connections: conns,
        total_transactions_count: txs.len(),
    };

    (StatusCode::OK, Json(response)).into_response()
}

// ЭНДПОИНТ: Получить список всех пользователей системы скоринга
async fn get_all_users(
    State(db): State<DatabaseConnection>
) -> impl IntoResponse {
    info!("Получен запрос на получение списка всех кошельков...");
    
    // Выгребаем все записи из таблицы user_scores через модель SeaORM
    match score::Entity::find().all(&db).await {
        Ok(users) => {
            info!("Успешно найдено {} кошельков в user_scores.", users.len());
            // Возвращаем HTTP 200 OK и сериализованный JSON массив
            (StatusCode::OK, Json(users)).into_response()
        },
        Err(e) => {
            tracing::error!("Ошибка при чтении таблицы user_scores: {:?}", e);
            (StatusCode::INTERNAL_SERVER_ERROR, format!("Ошибка БД: {:?}", e)).into_response()
        }
    }
}
