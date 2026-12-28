//! The web desktop's server side (client-architecture design D1, D2): the shell document
//! with its import map and Content-Security-Policy, the shell's assets, and the `[web]`
//! configuration section, the modules' web bundles (D5) and the Web App Manifest.

use std::sync::Arc;

use http::HeaderValue;

mod bff;
mod bundles;
pub mod config;
pub mod desktop;
pub mod manifest;
mod migrations;
mod pwa;
mod serve;
mod share_page;
pub mod shell;
pub mod validator;

pub use bff::{BffServices, WebSessionSweeper, WebSessions};
pub use bundles::Bundles;
pub use config::{WebConfig, WebConfigError};
pub use migrations::migrations;
pub use shell::{Shell, ShellError};
pub use validator::{BundleWarning, WebBundleValidator, bundle_warnings};

/// The web desktop's routes, built once at startup.
#[derive(Debug, Clone)]
pub struct Web {
    state: Arc<serve::ShellState>,
}

impl Web {
    /// The web desktop with the shell compiled into this binary.
    ///
    /// # Errors
    ///
    /// A shell build the server refuses.
    pub fn new(config: &WebConfig) -> Result<Self, ShellError> {
        Ok(Self::with_shell(Shell::embedded()?, config))
    }

    /// The web desktop with `shell`; computes the document's Content-Security-Policy.
    #[must_use]
    pub fn with_shell(shell: Shell, config: &WebConfig) -> Self {
        let dev: Vec<String> = config.dev_sources().collect();
        let csp = serve::content_security_policy(shell.import_map_source().as_deref(), &dev);
        // Built only from the hash and validated origins: always a valid header value.
        let header = |policy: &str| {
            HeaderValue::from_str(policy).unwrap_or(HeaderValue::from_static("default-src 'none'"))
        };
        Self {
            state: Arc::new(serve::ShellState {
                shell,
                desktop_csp: header(&serve::desktop_policy(&csp)),
                csp: header(&csp),
            }),
        }
    }

    /// The shell this server serves.
    #[must_use]
    pub fn shell(&self) -> &Shell {
        &self.state.shell
    }

    /// `GET /ui/link-entry/{id}` for the share page; `build` is the manifest's build id.
    pub fn link_entry_router(bundles: Bundles, build: &str) -> axum::Router {
        share_page::router(bundles, build)
    }

    /// `GET /`, `GET /app/{*path}`, `GET /assets/{*file}`, `GET /manifest.webmanifest`,
    /// `GET /sw.js` and `GET /ui/modules/{id}/{*file}` for `bundles`, which need no
    /// authentication since they serve code, not data. The BFF's routes need the
    /// started core and come from [`bff_router`].
    pub fn router(&self, bundles: Bundles) -> axum::Router {
        serve::router(Arc::clone(&self.state))
            .merge(pwa::router(Arc::clone(&self.state)))
            .merge(bundles::router(bundles))
    }
}

/// The backend-for-frontend's routes ([`BFF_PATHS`]), built once the core has
/// started.
pub fn bff_router(services: BffServices) -> axum::Router {
    bff::router(services)
}

pub use bff::PATHS as BFF_PATHS;
