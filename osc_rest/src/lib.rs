pub mod api {
    pub mod stacks;
    pub mod auth;
    pub mod tenant;
    pub mod work_log;
}
pub mod application;
pub mod domain {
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
    pub mod docker;
    pub mod hris;
}
pub mod middleware {
    pub mod audit;
    pub mod rbac;
}

pub mod service {
    pub mod directus_client;
    pub mod work_logger;
    pub mod directus_queue;
    pub mod log_rotator;
}
