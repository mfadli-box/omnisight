use crate::domain::container::docker_engine::{Compose, Error};
use bollard::query_parameters as params;
use bollard::{
    errors::Error as DockerError,
    models::{
        ContainerCreateBody, ContainerStatsResponse, ContainerSummary, EndpointSettings,
        HostConfig, NetworkCreateRequest, NetworkingConfig,
    },
    query_parameters::{
        CreateContainerOptionsBuilder, ListContainersOptionsBuilder, StatsOptionsBuilder,
    },
    Docker, API_DEFAULT_VERSION,
};
use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) const COMPANY: &str = "omnisight.ct01.company";
const STACK: &str = "omnisight.ct01.stack";
const SERVICE: &str = "omnisight.ct01.service";
const SPEC: &str = "omnisight.ct01.spec";

pub(crate) fn engine_error(err: DockerError) -> Error {
    match err {
        DockerError::DockerResponseServerError {
            status_code: 404, ..
        } => Error::Missing,
        DockerError::DockerResponseServerError {
            status_code: 409, ..
        } => Error::Conflict,
        _ => Error::Unavailable,
    }
}

pub(crate) fn local_engine() -> Result<Docker, Error> {
    Docker::connect_with_unix("/var/run/docker.sock", 20, API_DEFAULT_VERSION).map_err(engine_error)
}

pub(crate) async fn tenant_containers(
    docker: &Docker,
    company: Uuid,
) -> Result<Vec<ContainerSummary>, Error> {
    let filters = HashMap::from([(
        "label",
        vec![
            format!("{COMPANY}={company}"),
            STACK.to_string(),
            SERVICE.to_string(),
        ],
    )]);
    let options = ListContainersOptionsBuilder::default()
        .all(true)
        .filters(&filters)
        .build();
    docker
        .list_containers(Some(options))
        .await
        .map_err(engine_error)
}

pub struct Stack {
    docker: Docker,
    company: Uuid,
    name: String,
}

impl Stack {
    pub fn connect(company: Uuid, name: String) -> Result<Self, Error> {
        let docker = local_engine()?;
        Ok(Self {
            docker,
            company,
            name,
        })
    }

    fn labels(&self) -> HashMap<String, String> {
        HashMap::from([
            (COMPANY.into(), self.company.to_string()),
            (STACK.into(), self.name.clone()),
        ])
    }

    async fn members(&self) -> Result<Vec<ContainerSummary>, Error> {
        let labels: Vec<_> = self
            .labels()
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let filters = HashMap::from([("label", labels)]);
        let options = ListContainersOptionsBuilder::default()
            .all(true)
            .filters(&filters)
            .build();
        self.docker
            .list_containers(Some(options))
            .await
            .map_err(engine_error)
    }

    async fn network(&self, name: &str, digest: &str) -> Result<String, Error> {
        let mut labels = self.labels();
        labels.insert(SPEC.into(), digest.into());
        match self
            .docker
            .inspect_network(name, None::<params::InspectNetworkOptions>)
            .await
        {
            Ok(network) => {
                if network.labels.as_ref() != Some(&labels) {
                    return Err(Error::Conflict);
                }
                network.id.ok_or(Error::Unavailable)
            }
            Err(DockerError::DockerResponseServerError {
                status_code: 404, ..
            }) => {
                let body = NetworkCreateRequest {
                    name: name.into(),
                    driver: Some("bridge".into()),
                    labels: Some(labels),
                    ..Default::default()
                };
                Ok(self
                    .docker
                    .create_network(body)
                    .await
                    .map_err(engine_error)?
                    .id)
            }
            Err(e) => Err(engine_error(e)),
        }
    }

    pub async fn deploy(&self, spec: Compose, env: Vec<String>, digest: &str) -> Result<(), Error> {
        let prefix = format!("ct01_{}_{}", self.company.simple(), self.name);
        let previous = self.members().await?;
        for service in spec.services.values() {
            self.docker
                .inspect_image(&service.image)
                .await
                .map_err(engine_error)?;
        }
        let network = self.network(&prefix, digest).await?;
        for (service, config) in spec.services {
            let member = previous
                .iter()
                .find(|m| m.labels.as_ref().and_then(|l| l.get(SERVICE)) == Some(&service));
            let id = if let Some(member) = member {
                if member
                    .labels
                    .as_ref()
                    .and_then(|l| l.get(SPEC))
                    .map(String::as_str)
                    != Some(digest)
                {
                    return Err(Error::Conflict);
                }
                if running(member) {
                    continue;
                }
                member.id.clone().ok_or(Error::Unavailable)?
            } else {
                let alias = config.container_name.unwrap_or_else(|| service.clone());
                let name = format!("{prefix}_{alias}");
                let mut labels = self.labels();
                labels.insert(SERVICE.into(), service.clone());
                labels.insert(SPEC.into(), digest.into());
                let endpoints = HashMap::from([(
                    network.clone(),
                    EndpointSettings {
                        aliases: Some(vec![service, alias]),
                        ..Default::default()
                    },
                )]);
                let body = ContainerCreateBody {
                    image: Some(config.image),
                    env: Some(env.clone()),
                    labels: Some(labels),
                    host_config: Some(HostConfig {
                        network_mode: Some(network.clone()),
                        cap_drop: Some(vec!["ALL".into()]),
                        security_opt: Some(vec!["no-new-privileges:true".into()]),
                        ..Default::default()
                    }),
                    networking_config: Some(NetworkingConfig {
                        endpoints_config: Some(endpoints),
                    }),
                    ..Default::default()
                };
                let options = CreateContainerOptionsBuilder::default().name(&name).build();
                self.docker
                    .create_container(Some(options), body)
                    .await
                    .map_err(engine_error)?
                    .id
            };
            self.docker
                .start_container(&id, None::<params::StartContainerOptions>)
                .await
                .map_err(engine_error)?;
        }
        Ok(())
    }

    pub async fn lifecycle(&self, action: &str) -> Result<(), Error> {
        let members = self.members().await?;
        if members.is_empty() {
            return Err(Error::Missing);
        }
        for m in members {
            let id = m.id.as_deref().ok_or(Error::Unavailable)?;
            match action {
                "start" if !running(&m) => {
                    self.docker
                        .start_container(id, None::<params::StartContainerOptions>)
                        .await
                }
                "stop" if running(&m) => {
                    self.docker
                        .stop_container(id, None::<params::StopContainerOptions>)
                        .await
                }
                "restart" => {
                    self.docker
                        .restart_container(id, None::<params::RestartContainerOptions>)
                        .await
                }
                "start" | "stop" => Ok(()),
                _ => return Err(Error::Invalid),
            }
            .map_err(engine_error)?;
        }
        Ok(())
    }

    pub async fn status(&self) -> Result<Vec<Value>, Error> {
        let members = self.members().await?;
        if members.is_empty() {
            return Err(Error::Missing);
        }
        stream::iter(members)
            .map(|m| async move {
                let id = m.id.as_deref().ok_or(Error::Unavailable)?;
                let stats = if running(&m) {
                    let options = StatsOptionsBuilder::default().stream(false).build();
                    self.docker
                        .stats(id, Some(options))
                        .try_next()
                        .await
                        .map_err(engine_error)?
                } else {
                    None
                };
                let memory = stats.as_ref().and_then(|s| s.memory_stats.as_ref());
                Ok(
                    json!({"service": m.labels.as_ref().and_then(|l| l.get(SERVICE)),
                "state": m.state, "status": m.status,
                "cpu_percent": stats.as_ref().and_then(cpu_percent),
                "memory_bytes": memory.and_then(|m| m.usage),
                "memory_limit_bytes": memory.and_then(|m| m.limit)}),
                )
            })
            .buffered(4)
            .try_collect()
            .await
    }
}

fn running(m: &ContainerSummary) -> bool {
    m.state == Some(bollard::models::ContainerSummaryStateEnum::RUNNING)
}

fn cpu_percent(s: &ContainerStatsResponse) -> Option<f64> {
    let now = s.cpu_stats.as_ref()?;
    let prev = s.precpu_stats.as_ref()?;
    let used = now
        .cpu_usage
        .as_ref()?
        .total_usage?
        .checked_sub(prev.cpu_usage.as_ref()?.total_usage?)?;
    let system = now.system_cpu_usage?.checked_sub(prev.system_cpu_usage?)?;
    let cores = now.online_cpus?;
    (system > 0 && cores > 0).then(|| 100.0 * cores as f64 * used as f64 / system as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "Memerlukan socket Docker dan image uji lokal yang tetap berjalan"]
    async fn ct01_docker_lifecycle() {
        let image = std::env::var("CT01_TEST_IMAGE").unwrap();
        let company = Uuid::new_v4();
        let name = "smoke";
        let prefix = format!("ct01_{}_{name}", company.simple());
        let stack = Stack::connect(company, name.into()).unwrap();
        let yaml = format!("services:\n  worker:\n    image: {image}");
        let result: Result<(), Error> = async {
            for _ in 0..2 {
                stack
                    .deploy(Compose::parse(&yaml)?, vec![], "smoke")
                    .await?;
            }
            let stats = stack.status().await?;
            if stats.len() != 1
                || stats[0]["state"] != "running"
                || !stats[0]["cpu_percent"].is_number()
                || !stats[0]["memory_bytes"].is_number()
            {
                return Err(Error::Unavailable);
            }
            let other = Stack::connect(Uuid::new_v4(), name.into())?;
            if !matches!(other.status().await, Err(Error::Missing)) {
                return Err(Error::Conflict);
            }
            stack.lifecycle("stop").await?;
            if stack.status().await?[0]["state"] != "exited" {
                return Err(Error::Conflict);
            }
            stack.lifecycle("start").await?;
            stack.lifecycle("restart").await?;
            if stack.status().await?[0]["state"] != "running" {
                return Err(Error::Conflict);
            }
            Ok(())
        }
        .await;
        for m in stack.members().await.unwrap() {
            let options = params::RemoveContainerOptionsBuilder::default()
                .force(true)
                .v(true)
                .build();
            stack
                .docker
                .remove_container(&m.id.unwrap(), Some(options))
                .await
                .unwrap();
        }
        if stack
            .docker
            .inspect_network(&prefix, None::<params::InspectNetworkOptions>)
            .await
            .is_ok()
        {
            stack.docker.remove_network(&prefix).await.unwrap();
        }
        result.unwrap();
    }
}
