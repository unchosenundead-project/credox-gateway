use axum::{extract::{Path, State}, http::StatusCode, response::IntoResponse, Json};
use sea_orm::{DatabaseConnection, EntityTrait, QueryFilter, ColumnTrait, Condition};
use serde::Serialize;
use tracing::info;
use crate::models::{score, transactions, user_connections};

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

// Handler 1: Список верифицированных кошельков (Левая панель)
pub async fn get_all_users(
    State(db): State<DatabaseConnection>,
) -> impl IntoResponse {
    info!("Получен запрос на список всех кошельков...");
    match score::Entity::find().all(&db).await {
        Ok(users) => (StatusCode::OK, Json(users)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Ошибка БД: {:?}", e)).into_response(),
    }
}

// Handler 2: HTML витрина аналитики рисков (Правая панель)
pub async fn get_wallet_profile_html(
    Path(wallet): Path<String>,
    State(db): State<DatabaseConnection>,
) -> impl IntoResponse {
    info!("Запрос HTML-профиля для кошелька: {}", wallet);

    // 1. Проверяем, есть ли у кошелька системные транзакции (например, ACCOUNT_CREATED как у Aion)
    let has_txs = transactions::Entity::find()
        .filter(transactions::Column::WalletAddress.eq(&wallet))
        .all(&db)
        .await
        .unwrap_or_default();

    // 2. Ищем посчитанный скоринг в базе
    let active_score = match score::Entity::find_by_id(&wallet).one(&db).await.unwrap_or_default() {
        Some(s) => s,
        None => {
            // Если в user_scores пусто, но в транзакциях есть след (это Aion)
            if !has_txs.is_empty() {
                score::Model {
                    wallet_address: wallet.clone(),
                    base_score: 300, // 👈 Новым Web3-кошелькам без истории даем базовый стартовый скор 300!
                    graph_penalty: 0,
                    final_score: 300,
                }
            } else {
                // Если кошелек вообще левый/технический
                score::Model {
                    wallet_address: wallet.clone(),
                    base_score: 750,
                    graph_penalty: 0,
                    final_score: 750,
                }
            }
        }
    };

    let connections = user_connections::Entity::find().filter(user_connections::Column::SourceWallet.eq(&wallet)).all(&db).await.unwrap_or_default();
    
    let raw_txs = transactions::Entity::find()
        .filter(
            Condition::any()
                .add(transactions::Column::WalletAddress.eq(&wallet))
                .add(transactions::Column::Counterparty.eq(&wallet))
        )
        .all(&db)
        .await
        .unwrap_or_default();

    let mut tx_rows_html = String::new();
    if raw_txs.is_empty() {
        tx_rows_html.push_str("<tr><td colspan='4' class='p-8 text-center text-gray-500 font-mono text-xs'>ℹ️ Финансовая история пуста. Кошелек недавно зарегистрирован в Web3-сети.</td></tr>");
    } else {
        for t in raw_txs {
            if t.tx_type == "ACCOUNT_CREATED" { continue; }
            let is_risky = t.tx_type == "GAMBLING" || t.tx_type == "TRANSFER_OUT";
            let bg_color = if is_risky { "bg-red-500/[0.02]" } else { "bg-emerald-500/[0.01]" };
            let text_color = if is_risky { "text-red-400" } else { "text-emerald-400" };
            let badge = if is_risky { "bg-red-500/10 text-red-400" } else { "bg-emerald-500/10 text-emerald-400" };
            
            tx_rows_html.push_str(&format!(
                "<tr class='{bg_color} border-b border-gray-800/30'><td class='p-4'><span class='{badge} px-2 py-1 rounded text-[10px] font-bold'>{}</span></td><td class='p-4 text-gray-400 font-mono'>{}...</td><td class='p-4 text-right font-bold {text_color}'>{} SOL</td><td class='p-4 text-gray-400 font-mono'>{}</td></tr>",
                t.tx_type, &t.tx_signature[0..std::cmp::min(24, t.tx_signature.len())], t.amount_lamports as f64 / 1_000_000_000.0,
                if is_risky { "Выявлена угроза безопасности" } else { "Легитимная транзакция" }
            ));
        }
    }

    let graph_html = if !connections.is_empty() {
        format!("<div class='bg-red-500/5 border border-red-500/20 rounded-2xl p-5 mb-6'><h3 class='text-xs font-bold text-red-400 uppercase font-mono mb-2'>⚠️ Выявлено графовое заражение риском</h3><div class='text-xs text-gray-400 font-mono'>Кошелек связан транзакциями TRANSFER_OUT со скрытыми угрозами. Штраф: -{} баллов.</div></div>", active_score.graph_penalty)
    } else { "".to_string() };

    let final_html = format!(
        "<div class='space-y-6 w-full font-sans'><div class='bg-gray-900 border border-gray-800 rounded-2xl p-6 flex justify-between items-center'><div class='space-y-1'><div class='text-sm text-gray-400 font-mono'>Profile: {}</div><div class='text-xs text-gray-500 font-mono'>Base Score: {} | Penalty: -{}</div></div><div class='text-right font-mono text-4xl font-black text-indigo-400'>{} pts</div></div>{}<div class='border border-gray-800 rounded-2xl overflow-hidden bg-gray-900/20'><table class='w-full text-left text-xs border-collapse'><thead><tr class='bg-gray-900/50 text-gray-400 font-mono border-b border-gray-800'><th class='p-4'>Тип</th><th class='p-4'>Сигнатура</th><th class='p-4 text-right'>Сумма</th><th class='p-4'>Анализ</th></tr></thead><tbody>{}</tbody></table></div></div>",
        wallet, active_score.base_score, active_score.graph_penalty, active_score.final_score, graph_html, tx_rows_html
    );

    (StatusCode::OK, axum::response::Html(final_html)).into_response()
}

// Handler 3: Сырые JSON-данные для REST-запросов
pub async fn get_wallet_scoring(
    Path(wallet): Path<String>,
    State(db): State<DatabaseConnection>,
) -> impl IntoResponse {
    info!("Получен запрос скоринга для кошелька: {}", wallet);

    let txs = match transactions::Entity::find().filter(transactions::Column::WalletAddress.eq(&wallet)).all(&db).await {
        Ok(t) => t,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Ошибка БД").into_response(),
    };

    let conns = user_connections::Entity::find().filter(user_connections::Column::SourceWallet.eq(&wallet)).all(&db).await.unwrap_or_default();
    let score_record = score::Entity::find_by_id(&wallet).one(&db).await.unwrap_or_default();

    let mut total_income_lamports = 0i64;
    let mut total_gambling_lamports = 0i64;

    for tx in &txs {
        if tx.tx_type == "INCOME" || tx.tx_type == "DEPOSIT" {
            total_income_lamports += tx.amount_lamports;
        } else if tx.tx_type == "GAMBLING" {
            total_gambling_lamports += tx.amount_lamports;
        }
    }

    let (base, penalty, final_s) = match score_record {
        Some(s) => (s.base_score, s.graph_penalty, s.final_score),
        None => (750, 0, 750),
    };

    let response = WalletScoreResponse {
        wallet_address: wallet,
        base_score: base,
        graph_penalty: penalty,
        final_score: final_s,
        total_income_sol: total_income_lamports as f64 / 1_000_000_000.0,
        total_gambling_sol: total_gambling_lamports as f64 / 1_000_000_000.0,
        risk_connections: conns,
        total_transactions_count: txs.len(),
    };

    (StatusCode::OK, Json(response)).into_response()
}
