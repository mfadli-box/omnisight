pub mod api {
    pub mod agent;
    pub mod audit_trail;
    pub mod auth;
    pub mod pam;
    pub mod stacks;
    pub mod tenant;
    pub mod threats;
    pub mod work_log;
}
pub mod application;
pub mod domain {
    pub mod pam {
        pub mod vault;
    }
    pub mod container {
        pub mod docker_engine;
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
    pub mod work_logger;
}
