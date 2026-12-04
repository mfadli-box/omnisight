pub mod api {
    pub mod agent;
    pub(crate) mod agent_reports;
    pub mod audit_trail;
    pub mod auth;
    pub mod containers;
    pub mod pam;
    pub mod stacks;
    pub mod tenant;
    pub mod threats;
    pub mod uptime;
    pub mod vhosts;
    pub mod work_log;
}
pub mod application;
pub mod domain {
    pub mod network {
        pub mod nginx_manager;
    }
    pub(crate) mod telemetry {
        pub(crate) mod ingest_handler;
        pub(crate) mod uptime_poller;
    }
    pub mod pam {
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
    pub mod docker;
    pub mod hris;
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
