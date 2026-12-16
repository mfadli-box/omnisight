use aws_sdk_s3::{
    config::{Credentials, Region, RequestChecksumCalculation},
    Client,
};
use aws_smithy_http_client::{tls, Builder as HttpClientBuilder};

use crate::config::DmsRustFsConfig;

pub(crate) fn client(config: DmsRustFsConfig, provider: &'static str) -> Client {
    let http = HttpClientBuilder::new()
        .tls_provider(tls::Provider::Rustls(
            tls::rustls_provider::CryptoMode::Ring,
        ))
        .build_https();
    Client::from_conf(
        aws_sdk_s3::Config::builder()
            .behavior_version_latest()
            .http_client(http)
            .endpoint_url(config.endpoint)
            .region(Region::new(config.region))
            .force_path_style(true)
            .credentials_provider(Credentials::new(
                config.access_key.trim(),
                config.secret_key.trim(),
                None,
                None,
                provider,
            ))
            .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
            .build(),
    )
}
