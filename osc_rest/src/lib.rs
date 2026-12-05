pub mod api {
    pub mod assets;
    pub mod dcim;
    pub mod store_cmdb;
    pub mod agent;
    pub(crate) mod agent_reports;
    pub mod audit_trail;
    pub mod auth;
    pub mod containers;
    pub mod pam;
    pub mod stacks;
    pub mod tenant;
    pub mod threats;
    pub mod siem;
    pub mod uptime;
    pub mod vhosts;
    pub mod ipam;
    pub mod work_log;
}
pub mod application;
pub mod domain {
    pub mod asset {
        pub mod hardware_service;
        pub mod dcim_service;
        pub mod store_cmdb_service;
    }
    pub(crate) mod siem {
        pub(crate) mod waf_interceptor;
    }
    pub mod network {
        pub mod nginx_manager;
        pub mod ipam_service;
    }
    pub(crate) mod telemetry {
        pub(crate) mod ingest_handler;
        pub(crate) mod uptime_poller;
    }
    pub mod pam {
        pub(crate) mod bastion_handler;
        pub mod vault;
    }
    pub mod container {
        pub mod docker_engine;
        pub mod image_handler;
        pub mod terminal_handler;
    }
    pub mod ag {
        pub mod directus_sync;
    }
    pub mod audit {
        pub mod interceptor;
    }
    pub mod auth {
        pub mod hris_client;
    }
}
pub mod infrastructure {
    pub(crate) mod area_scope;
    pub(crate) mod ipam;
    pub(crate) mod asset_store;
    pub(crate) mod dcim_store;
    pub(crate) mod store_cmdb;
    pub mod docker;
    pub mod hris;
    pub(crate) mod pam_audit;
    pub(crate) mod pam_ssh;
    pub(crate) mod rustfs;
    pub(crate) mod telemetry;
}
pub mod middleware {
    pub mod audit;
    pub mod rbac;
    pub mod waf;
}

pub mod service {
    pub mod directus_client;
    pub mod directus_queue;
    pub mod log_rotator;
    pub mod nginx_generator;
    pub mod uptime_checker;
    pub mod work_logger;
}
