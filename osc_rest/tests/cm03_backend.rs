use osc_rest::{domain::audit::interceptor::drain, service::log_rotator::cycle};
use serde_json::Value;
use sqlx::PgPool;

#[sqlx::test]
#[ignore = "Memerlukan PostgreSQL sementara dan role omnisight_app"]
async fn committed_mutations_and_policy_rotation(
    db: PgPool,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    for script in [
        include_str!("../../osc_base/init/01_dat.sql"),
        include_str!("../../osc_base/init/02_tsx.sql"),
        include_str!("../../osc_base/init/03_log.sql"),
        include_str!("../src/infrastructure/cm03.sql"),
        include_str!("../src/infrastructure/cm03.sql"),
    ] {
        sqlx::raw_sql(script).execute(&db).await?;
    }
    sqlx::raw_sql(
        "INSERT INTO dat_company(company_code,company_name) VALUES ('QA','private text');
        UPDATE dat_company SET is_active=false WHERE company_code='QA';
        DELETE FROM dat_company WHERE company_code='QA';",
    )
    .execute(&db)
    .await?;
    sqlx::raw_sql("BEGIN; INSERT INTO dat_company(company_code,company_name) VALUES ('RB','rollback'); ROLLBACK;").execute(&db).await?;
    assert_eq!(drain(&db).await?, 3);
    assert_eq!(drain(&db).await?, 0);
    let rows: Vec<(String, Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT action,old_values,new_values FROM trx_audit_trail ORDER BY created_at",
    )
    .fetch_all(&db)
    .await?;
    assert!(rows[0].1.is_none());
    assert_eq!(rows[0].2.as_ref().unwrap()["company_name"], "[REDACTED]");
    assert_eq!(rows[1].1.as_ref().unwrap()["is_active"], true);
    assert_eq!(rows[1].2.as_ref().unwrap()["is_active"], false);
    assert!(rows[2].2.is_none());
    sqlx::raw_sql("CREATE TABLE test_old PARTITION OF trx_audit_trail FOR VALUES FROM ('2000-01-01') TO ('2000-02-01');
        INSERT INTO dat_log_rotation_policy(target_table_name) VALUES ('trx_audit_trail');
        INSERT INTO dat_log_rotation_policy(target_table_name) VALUES ('dat_user');").execute(&db).await?;
    assert!(!cycle(&db, None).await?);
    let jobs: Vec<String> =
        sqlx::query_scalar("SELECT status FROM trx_job_execution ORDER BY status")
            .fetch_all(&db)
            .await?;
    assert_eq!(jobs, ["FAILED", "SUCCESS"]);
    assert!(sqlx::query_scalar::<_,bool>("SELECT to_regclass('test_old') IS NULL AND to_regclass('trx_audit_trail_default') IS NOT NULL").fetch_one(&db).await?);
    sqlx::raw_sql("CREATE TABLE log_cm03_test(created_at timestamptz NOT NULL) PARTITION BY RANGE(created_at);
        CREATE TABLE log_cm03_test_default PARTITION OF log_cm03_test DEFAULT;
        INSERT INTO log_cm03_test VALUES (now());
        INSERT INTO dat_log_rotation_policy(target_table_name) VALUES ('log_cm03_test');
        UPDATE dat_log_rotation_policy SET is_enabled=false WHERE target_table_name='dat_user';").execute(&db).await?;
    assert!(cycle(&db, None).await?);
    assert!(sqlx::query_scalar::<_,bool>("SELECT count(*)=1 AND bool_and(tableoid <> 'log_cm03_test_default'::regclass) FROM log_cm03_test").fetch_one(&db).await?);
    Ok(())
}

#[sqlx::test]
#[ignore = "Memerlukan PostgreSQL dan RustFS sementara dengan bucket cm03-test"]
async fn archive_requires_successful_rustfs_put(
    db: PgPool,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    for schema in [
        include_str!("../../osc_base/init/01_dat.sql"),
        include_str!("../../osc_base/init/02_tsx.sql"),
        include_str!("../../osc_base/init/03_log.sql"),
        include_str!("../src/infrastructure/cm03.sql"),
    ] {
        sqlx::raw_sql(schema).execute(&db).await?;
    }
    sqlx::raw_sql("CREATE TABLE archive_test_old PARTITION OF trx_audit_trail FOR VALUES FROM ('2000-01-01') TO ('2000-02-01');
        INSERT INTO trx_audit_trail(created_at,action,resource_name) VALUES ('2000-01-02','UPDATE','cm03_archive_fixture');
        INSERT INTO dat_log_rotation_policy(target_table_name,expire_action,archive_bucket)
        VALUES ('trx_audit_trail','ARCHIVE_TO_RUSTFS','cm03-missing-bucket');").execute(&db).await?;
    assert!(!cycle(&db, None).await?);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM archive_test_old")
            .fetch_one(&db)
            .await?,
        1
    );
    sqlx::query("UPDATE dat_log_rotation_policy SET archive_bucket='cm03-test'")
        .execute(&db)
        .await?;
    assert!(cycle(&db, None).await?);
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT to_regclass('archive_test_old') IS NULL")
            .fetch_one(&db)
            .await?
    );
    Ok(())
}
