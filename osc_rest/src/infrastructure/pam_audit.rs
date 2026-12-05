use sqlx::PgPool;
use std::net::SocketAddr;
use uuid::Uuid;

pub(crate) struct Audit {
    pub db: PgPool,
    pub session: Uuid,
    pub user: Uuid,
    pub host: String,
}
impl Audit {
    fn insert<'a>(
        &'a self,
        status: &'static str,
    ) -> sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments> {
        sqlx::query("INSERT INTO log_pam_access(pam_session_id,user_id,target_host,target_protocol,connection_status) VALUES($1,$2,$3::text::inet,'SSH',$4)")
            .bind(self.session).bind(self.user).bind(&self.host).bind(status)
    }
    pub async fn event(&self, status: &'static str) -> sqlx::Result<()> {
        self.insert(status).execute(&self.db).await?;
        Ok(())
    }
    pub async fn start(&self, credential: Uuid, peer: SocketAddr, path: &str) -> sqlx::Result<()> {
        let mut tx = self.db.begin().await?;
        sqlx::query("INSERT INTO trx_pam_session(session_id,credential_id,user_id,client_ip,recording_file_path) VALUES($1,$2,$3,$4::text::inet,$5)")
            .bind(self.session).bind(credential).bind(self.user).bind(peer.ip().to_string()).bind(path).execute(&mut *tx).await?;
        self.insert("CONNECTED").execute(&mut *tx).await?;
        tx.commit().await
    }
    pub async fn finish(&self, status: &'static str) {
        let mut delay = 1;
        while self.try_finish(status).await.is_err() {
            tracing::error!(session = %self.session, "PAM session finalization failed, retrying");
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
        }
    }

    async fn try_finish(&self, status: &'static str) -> sqlx::Result<()> {
        let mut tx = self.db.begin().await?;
        let updated = sqlx::query(
            "UPDATE trx_pam_session SET is_active=false,ended_at=now() WHERE session_id=$1 AND is_active",
        )
        .bind(self.session)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() > 0 {
            self.insert(status).execute(&mut *tx).await?;
        }
        tx.commit().await
    }
}
