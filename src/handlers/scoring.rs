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

pub async fn get_wallet_profile_html(
    Path(wallet): Path<String>,
    State(db): State<DatabaseConnection>,
) -> impl IntoResponse {
    info!("Запрос HTML-профиля для кошелька: {}", wallet);

        // 1. Сначала выгребаем ВСЕ транзакции кошелька
    let raw_txs = transactions::Entity::find()
        .filter(
            Condition::any()
                .add(transactions::Column::WalletAddress.eq(&wallet))
                .add(transactions::Column::Counterparty.eq(&wallet))
        )
        .all(&db)
        .await
        .unwrap_or_default();

    // 2. Ищем посчитанный скоринг в базе. Если риск-воркер еще не обновил — считаем на лету!
    let active_score = match score::Entity::find_by_id(&wallet).one(&db).await.unwrap_or_default() {
        Some(s) => s,
        None => {
            // Проверяем: если это Aion (есть транзакция создания аккаунта, но нет финансовой истории)
            let is_new_account = raw_txs.iter().any(|t| t.tx_type == "ACCOUNT_CREATED");
            if is_new_account {
                score::Model {
                    wallet_address: wallet.clone(),
                    base_score: 300, // 👈 Новым Web3-профилям без истории даем базовый стартовый скор 300!
                    graph_penalty: 0,
                    final_score: 300,
                }
            } else {
                // Если кошелек вообще левый/технический/пустой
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

    // 🟢🟡🔴 Динамический расчет цвета для главного рейтинга (pts)
    let (score_color, score_status) = if active_score.final_score < 400 {
        ("text-red-500", "CRITICAL RISK")
    } else if active_score.final_score <= 650 {
        ("text-amber-500", "WARNING / INFECTED")
    } else {
        ("text-emerald-500", "TRUSTED WEB3 PROFILE")
    };

    let mut tx_rows_html = String::new();
    if raw_txs.is_empty() {
        tx_rows_html.push_str("<tr><td colspan='4' class='p-8 text-center text-gray-500 font-mono text-xs'>ℹ️ Финансовая история пуста. Кошелек недавно зарегистрирован в Web3-сети.</td></tr>");
    } else {
        for t in raw_txs {
            if t.tx_type == "ACCOUNT_CREATED" { continue; }

            // 🎨 Логика цветовой раскраски для каждой отдельной транзакции
            let (bg_color, text_color, badge_style, analysis_text) = match t.tx_type.as_str() {
                "GAMBLING" => (
                    "bg-red-950/20", 
                    "text-red-400", 
                    "bg-red-500/10 border border-red-500/20 text-red-400", 
                    "🚫 КРИТИЧЕСКАЯ ЛУДОМАНИЯ / СЛИВ В КАЗИНО"
                ),
                "TRANSFER_OUT" => (
                    "bg-amber-950/10", 
                    "text-amber-400", 
                    "bg-amber-500/10 border border-amber-500/20 text-amber-400", 
                    "⚠️ ПОДОЗРИТЕЛЬНЫЙ ВЫВОД / РИСК ЗАРАЖЕНИЯ ГРАФА"
                ),
                "INCOME" | "DEPOSIT" => (
                    "bg-emerald-950/10", 
                    "text-emerald-400", 
                    "bg-emerald-500/10 border border-emerald-500/20 text-emerald-400", 
                    "✅ ЛЕГИТИМНЫЙ ПРИХОД / СТАБИЛЬНЫЙ БАЛАНС"
                ),
                _ => (
                    "bg-gray-900/50", 
                    "text-gray-400", 
                    "bg-gray-500/10 text-gray-400", 
                    "Системная транзакция"
                )
            };
            
            tx_rows_html.push_str(&format!(
                "<tr class='{bg_color} border-b border-gray-800/40 font-mono text-xs transition-colors hover:bg-gray-800/10'>\
                    <td class='p-4'><span class='{badge_style} px-2 py-0.5 rounded text-[10px] font-bold tracking-wider'>{}</span></td>\
                    <td class='p-4 text-gray-500'>{}...</td>\
                    <td class='p-4 text-right font-bold {text_color}'>{} SOL</td>\
                    <td class='p-4 font-semibold {text_color}'>{}</td>\
                 </tr>",
                t.tx_type, &t.tx_signature[0..std::cmp::min(24, t.tx_signature.len())], t.amount_lamports as f64 / 1_000_000_000.0, analysis_text
            ));
        }
    }

    let graph_html = if !connections.is_empty() {
        format!(
            "<div class='bg-amber-500/5 border border-amber-500/20 rounded-2xl p-5 mb-6 font-mono'>\
                <h3 class='text-xs font-bold text-amber-400 uppercase tracking-wider mb-2'>⚠️ ВЫЯВЛЕНО ГРАФОВОЕ ЗАРАЖЕНИЕ РИСКОМ</h3>\
                <div class='text-xs text-gray-400'>Кошелек связан прямыми транзакциями TRANSFER_OUT со скрытыми угрозами или нелегальными хабами. Наложен штраф: <span class='text-amber-400 font-bold'>-{} баллов</span>.</div>\
             </div>", active_score.graph_penalty
        )
    } else { "".to_string() };

    let final_html = format!(
        "<div class='space-y-6 w-full font-mono text-gray-300'>\
            <div class='bg-gray-950 border border-gray-800/80 rounded-2xl p-6 flex justify-between items-center shadow-2xl'>\
                <div class='space-y-2'>\
                    <div class='text-xs text-gray-500 uppercase tracking-widest'>Web3 Risk Profile Explorer</div>\
                    <div class='text-sm text-gray-400 break-all select-all bg-gray-900/50 px-3 py-1.5 rounded border border-gray-800/50'>ADDR: {}</div>\
                    <div class='text-xs text-gray-500'>Base Metrics: <span class='text-gray-400'>{}</span> | Graph Penalty: <span class='text-amber-500'>-{}</span></div>\
                </div>\
                <div class='text-right px-4 py-2 bg-gray-900/40 rounded-xl border border-gray-800/30'>\
                    <div class='text-xs font-bold {score_color} tracking-widest uppercase mb-1'>{}</div>\
                    <div class='text-4xl font-black {score_color} tracking-tighter'>{} pts</div>\
                </div>\
            </div>\
            {}\
            <div class='border border-gray-800/80 rounded-2xl overflow-hidden bg-gray-950 shadow-2xl'>\
                <table class='w-full text-left text-xs border-collapse'>\
                    <thead>\
                        <tr class='bg-gray-900/80 text-gray-400 font-bold border-b border-gray-800'>\
                            <th class='p-4 tracking-wider'>ОПЕРАЦИЯ</th>\
                            <th class='p-4 tracking-wider'>СИГНАТУРА БЛОКА</th>\
                            <th class='p-4 text-right tracking-wider'>ОБЪЕМ</th>\
                            <th class='p-4 tracking-wider'>АНТИФРОД АНАЛИЗ КАНАЛА</th>\
                        </tr>\
                    </thead>\
                    <tbody>{}</tbody>\
                </table>\
            </div>\
         </div>",
        active_score.wallet_address, active_score.base_score, active_score.graph_penalty, score_status, active_score.final_score, graph_html, tx_rows_html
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
