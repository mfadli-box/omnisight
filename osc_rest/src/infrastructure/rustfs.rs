use std::{
    env,
    error::Error,
    sync::OnceLock,
    time::{Duration, SystemTime},
};

pub(crate) async fn put(
    bucket: &str,
    segments: &[&str],
    hash: &str,
    body: reqwest::Body,
    size: u64,
    timeout: Duration,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    if bucket.is_empty()
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        || bucket == "."
        || bucket == ".."
    {
        return Err("invalid archive bucket".into());
    }
    let mut url = reqwest::Url::parse(&env::var("RUSTFS_ENDPOINT")?)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("invalid archive endpoint".into());
    }
    url.path_segments_mut()
        .map_err(|_| "invalid endpoint")?
        .pop_if_empty()
        .push(bucket)
        .extend(segments.iter().copied());
    let access = env::var("RUSTFS_ACCESS_KEY")?;
    let secret = env::var("RUSTFS_SECRET_KEY")?;
    let region = env::var("RUSTFS_REGION").unwrap_or_else(|_| "us-east-1".into());
    let utc: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
    let date = utc.format("%Y%m%d").to_string();
    let timestamp = utc.format("%Y%m%dT%H%M%SZ").to_string();
    let host = url.authority();
    let headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!("PUT\n{}\n\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{timestamp}\n\n{headers}\n{hash}", url.path());
    let digest = ring::digest::digest(&ring::digest::SHA256, canonical.as_bytes());
    let scope = format!("{date}/{region}/s3/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
        data_encoding::HEXLOWER.encode(digest.as_ref())
    );
    let mut signing_key =
        ring::hmac::Key::new(ring::hmac::HMAC_SHA256, format!("AWS4{secret}").as_bytes());
    for component in [&*date, &*region, "s3", "aws4_request"] {
        let tag = ring::hmac::sign(&signing_key, component.as_bytes());
        signing_key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, tag.as_ref());
    }
    let signature = ring::hmac::sign(&signing_key, to_sign.as_bytes());
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={headers}, Signature={}",
        data_encoding::HEXLOWER.encode(signature.as_ref())
    );
    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
        })
        .as_ref()
        .map_err(|_| "invalid storage client")?;
    let put = client
        .put(url)
        .timeout(timeout)
        .header("x-amz-date", timestamp)
        .header("x-amz-content-sha256", hash)
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header(reqwest::header::CONTENT_LENGTH, size);
    if put.body(body).send().await?.status() != reqwest::StatusCode::OK {
        return Err("RustFS did not confirm PUT".into());
    }
    Ok(())
}
