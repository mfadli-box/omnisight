use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub enum Error {
    Invalid,
    Missing,
    Conflict,
    Unavailable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compose {
    pub services: BTreeMap<String, Service>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub image: String,
    pub container_name: Option<String>,
}

pub fn valid_name(value: &str) -> bool {
    (1..=63).contains(&value.len())
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl Compose {
    pub fn parse(yaml: &str) -> Result<Self, Error> {
        let spec: Self = serde_yaml_ng::from_str(yaml).map_err(|_| Error::Invalid)?;
        let mut names = std::collections::HashSet::new();
        if !(1..=16).contains(&spec.services.len()) {
            return Err(Error::Invalid);
        }
        for (name, service) in &spec.services {
            let alias = service.container_name.as_ref().unwrap_or(name);
            let image = &service.image;
            if !valid_name(name)
                || !valid_name(alias)
                || !names.insert(alias)
                || image.is_empty()
                || image.len() > 255
                || !image.as_bytes()[0].is_ascii_alphanumeric()
                || !image
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"./:_@-".contains(&c))
            {
                return Err(Error::Invalid);
            }
        }
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compose_accepts_only_supported_service_fields() {
        assert!(Compose::parse("services:\n  web:\n    image: registry.local:5000/web:1").is_ok());
        for field in [
            "command: id",
            "entrypoint: sh",
            "volumes: []",
            "privileged: true",
            "container_name: bad/name",
            "environment: {}",
        ] {
            assert!(
                Compose::parse(&format!("services:\n  web:\n    image: web\n    {field}")).is_err()
            );
        }
        assert!(Compose::parse("services: {web: {image: 'web;id'}}").is_err());
    }
}
