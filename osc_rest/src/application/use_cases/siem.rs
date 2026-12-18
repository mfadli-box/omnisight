use std::{collections::HashSet, io, net::IpAddr, sync::Arc, time::Duration};

use serde::Deserialize;
use tokio::{sync::Notify, task::JoinSet, time::MissedTickBehavior};
use uuid::Uuid;

use crate::{
    domain::entities::siem::{BanIpRequest, BannedIpDTO, Detection, UnbanIpRequest},
    infrastructure::{
        connectors::{
            siem_jail::{absolute_path, Jail, JailConfig},
            syslog::{collect, LogSource},
        },
        repositories::siem_repo::SiemRepository,
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiemConfig {
    pub company_id: Uuid,
    pub sources: Vec<LogSource>,
    pub jail: Option<JailConfig>,
    pub protected_ips: HashSet<IpAddr>,
}

pub struct SiemService {
    pub repository: SiemRepository,
    company: Option<Uuid>,
    enforcement_enabled: bool,
    protected_ips: HashSet<IpAddr>,
    changed: Notify,
    pub(crate) storage: Option<aws_sdk_s3::Client>,
    pub(crate) rotated: Notify,
}

pub struct SiemWorker {
    pub archive_companies: Vec<Uuid>,
    sources: Vec<LogSource>,
    jail: Option<Jail>,
}

#[derive(Debug)]
pub(crate) enum SiemError {
    Invalid,
    NotFound,
    Capacity,
    Unavailable,
}

impl From<sqlx::Error> for SiemError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl SiemService {
    pub fn new(
        repository: SiemRepository,
        config: Option<SiemConfig>,
    ) -> io::Result<(Arc<Self>, SiemWorker)> {
        Self::with_storage(repository, config, None)
    }

    pub fn with_storage(
        repository: SiemRepository,
        config: Option<SiemConfig>,
        storage: Option<aws_sdk_s3::Client>,
    ) -> io::Result<(Arc<Self>, SiemWorker)> {
        let (company, sources, jail, protected_ips) = if let Some(config) = config {
            let mut paths = HashSet::new();
            if config.company_id.is_nil()
                || config.sources.len() > 16
                || !config
                    .sources
                    .iter()
                    .all(|source| absolute_path(&source.path) && paths.insert(&source.path))
            {
                return Err(io::Error::other("invalid SC01 log sources"));
            }
            (
                Some(config.company_id),
                config.sources,
                config.jail.map(Jail::new).transpose()?,
                config
                    .protected_ips
                    .into_iter()
                    .map(|ip| ip.to_canonical())
                    .collect(),
            )
        } else {
            (None, Vec::new(), None, HashSet::new())
        };
        let service = Arc::new(Self {
            repository,
            company,
            enforcement_enabled: jail.is_some(),
            protected_ips,
            changed: Notify::new(),
            storage,
            rotated: Notify::new(),
        });
        Ok((
            service,
            SiemWorker {
                sources,
                jail,
                archive_companies: company.into_iter().collect(),
            },
        ))
    }

    pub(crate) async fn ban(
        &self,
        company: Uuid,
        request: BanIpRequest,
    ) -> Result<BannedIpDTO, SiemError> {
        self.require_enforcement(company)?;
        let ip = request.ip_address.to_canonical();
        let reason = request.reason.trim();
        if !self.blockable(ip)
            || reason.is_empty()
            || reason.chars().count() > 200
            || reason.chars().any(char::is_control)
            || !(60..=604_800).contains(&request.duration_sec)
        {
            return Err(SiemError::Invalid);
        }
        let ban = self
            .repository
            .ban(company, ip, reason, request.duration_sec)
            .await?
            .ok_or(SiemError::Capacity)?;
        self.changed.notify_one();
        Ok(ban)
    }

    pub(crate) async fn unban(
        &self,
        company: Uuid,
        request: UnbanIpRequest,
    ) -> Result<(), SiemError> {
        self.require_enforcement(company)?;
        if !self
            .repository
            .unban(company, request.ip_address.to_canonical())
            .await?
        {
            return Err(SiemError::NotFound);
        }
        self.changed.notify_one();
        Ok(())
    }

    pub(crate) async fn record(&self, detection: Detection) -> Result<(), SiemError> {
        let company = self.company.ok_or(SiemError::Unavailable)?;
        let auto_ban =
            self.enforcement_enabled && detection.attack.auto_ban() && self.blockable(detection.ip);
        if self
            .repository
            .record(company, &detection, auto_ban)
            .await?
        {
            self.changed.notify_one();
        }
        Ok(())
    }

    fn require_enforcement(&self, company: Uuid) -> Result<(), SiemError> {
        if self.enforcement_enabled && self.company == Some(company) {
            Ok(())
        } else {
            Err(SiemError::Unavailable)
        }
    }

    fn blockable(&self, ip: IpAddr) -> bool {
        !ip.is_unspecified()
            && !ip.is_loopback()
            && !ip.is_multicast()
            && !matches!(ip, IpAddr::V4(ip) if ip.is_broadcast() || ip.is_link_local())
            && !matches!(ip, IpAddr::V6(ip) if ip.is_unicast_link_local())
            && !self.protected_ips.contains(&ip)
    }
}

impl SiemWorker {
    pub async fn run(self, service: Arc<SiemService>) {
        let mut workers = JoinSet::new();
        if service.storage.is_some() && !self.archive_companies.is_empty() {
            workers.spawn(
                service
                    .clone()
                    .archive_worker(service.company, self.archive_companies),
            );
        }
        for source in self.sources {
            workers.spawn(collect(service.clone(), source));
        }
        if let (Some(mut jail), Some(company)) = (self.jail, service.company) {
            workers.spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(5));
                tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
                let mut reported = false;
                loop {
                    tokio::select! {
                        _ = tick.tick() => {}
                        _ = service.changed.notified() => {}
                    }
                    let result = match service.repository.desired(company).await {
                        Ok(mut ips) => {
                            ips.retain(|&ip| service.blockable(ip));
                            jail.apply(&ips).await.is_ok()
                        }
                        Err(_) => false,
                    };
                    if !result && !reported {
                        tracing::warn!("SC01 jail reconciliation pending");
                    }
                    reported = !result;
                }
            });
        }
        while let Some(join) = workers.join_next().await {
            if join.is_err() {
                tracing::error!("SC01 worker terminated unexpectedly");
            }
        }
    }
}
