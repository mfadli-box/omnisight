use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub async fn for_user(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
) -> sqlx::Result<Transaction<'static, Postgres>> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT set_config('omnisight.user_id',$1,true), set_config('omnisight.company_id',$2,true)")
        .bind(user.to_string())
        .bind(company.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

pub async fn for_agent(db: &PgPool, agent: &str) -> sqlx::Result<Transaction<'static, Postgres>> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT set_config('omnisight.agent_id',$1,true)")
        .bind(agent)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
