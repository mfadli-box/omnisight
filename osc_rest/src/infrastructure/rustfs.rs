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
    let put = request(reqwest::Method::PUT, bucket, segments, "", hash)?
        .timeout(timeout)
        .header(reqwest::header::CONTENT_LENGTH, size);
    if put.body(body).send().await?.status() != reqwest::StatusCode::OK {
        return Err("RustFS did not confirm PUT".into());
    }
    Ok(())
}

type Failure = Box<dyn Error + Send + Sync>;
const EMPTY_HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

fn request(
    method: reqwest::Method,
    bucket: &str,
    segments: &[&str],
    query: &str,
    hash: &str,
) -> Result<reqwest::RequestBuilder, Failure> {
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
    if !query.is_empty() {
        url.set_query(Some(query));
    }
    let access = env::var("RUSTFS_ACCESS_KEY")?;
    let secret = env::var("RUSTFS_SECRET_KEY")?;
    let region = env::var("RUSTFS_REGION").unwrap_or_else(|_| "us-east-1".into());
    let utc: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
    let date = utc.format("%Y%m%d").to_string();
    let timestamp = utc.format("%Y%m%dT%H%M%SZ").to_string();
    let host = url.authority();
    let headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!("{method}\n{}\n{query}\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{timestamp}\n\n{headers}\n{hash}", url.path());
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
    Ok(client
        .request(method, url)
        .header("x-amz-date", timestamp)
        .header("x-amz-content-sha256", hash)
        .header(reqwest::header::AUTHORIZATION, authorization))
}

async fn read(
    bucket: &str,
    segments: &[&str],
    query: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, Failure> {
    let response = request(reqwest::Method::GET, bucket, segments, query, EMPTY_HASH)?
        .timeout(Duration::from_secs(5))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut response = response.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > limit {
            return Err("storage response exceeds limit".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(Some(data))
}

pub(crate) async fn get(
    bucket: &str,
    path: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, Failure> {
    read(bucket, &path.split('/').collect::<Vec<_>>(), "", limit).await
}

fn escape_query(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub(crate) async fn list_frames(
    bucket: &str,
    prefix: &str,
    after: Option<&str>,
    limit: u32,
) -> Result<Option<Vec<String>>, Failure> {
    use quick_xml::{events::Event, Reader};

    let mut query = format!(
        "list-type=2&max-keys={limit}&prefix={}",
        escape_query(prefix)
    );
    if let Some(after) = after {
        query.push_str(&format!("&start-after={}", escape_query(after)));
    }
    let Some(xml) = read(bucket, &[], &query, 64 * 1024).await? else {
        return Ok(None);
    };
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut keys = Vec::new();
    loop {
        match reader.read_event()? {
            Event::Start(tag) if tag.name().as_ref() == b"Key" => {
                keys.push(reader.read_text(tag.name())?.into_owned());
                if keys.len() > limit as usize {
                    return Err("storage key list exceeds limit".into());
                }
            }
            Event::DocType(_) => return Err("storage key list includes a DTD".into()),
            Event::Eof => break,
            _ => (),
        }
    }
    Ok(Some(keys))
}
