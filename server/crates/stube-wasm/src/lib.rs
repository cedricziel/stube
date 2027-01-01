//! Runs a WebAssembly component that was built outside Stube (change `wasm-modules`).
//!
//! The component's author is not trusted. It gets what the `wasm-module` world of
//! `stube-sdk/wit` offers and nothing else, and [`Limits`] bound what one call may use.

mod bindings;
mod limits;
mod module;
mod records;
mod schema;
mod state;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use wasmtime::component::{Component, InstancePre, Linker};
use wasmtime::{Config, Engine, Store, UpdateDeadline};

use bindings::stube::core::mcp_types::ToolSpec as Tool;
use bindings::{WasmModule, WasmModulePre};
pub use limits::Limits;
pub use module::{MANIFEST, Offer, Package, PackageError};
pub use records::{Caller, Rights, Seen};
use state::State;

/// How often a running component yields to the other work of the server.
const TICK: Duration = Duration::from_millis(10);

/// Why a component was left out.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The file is larger than [`Limits::component`].
    #[error("the component has {size} bytes; at most {limit} are allowed")]
    TooLarge {
        /// The size of the file.
        size: usize,
        /// The limit.
        limit: usize,
    },
    /// The component needs something that the `wasm-module` world does not offer.
    #[error("the component needs `{0}`, which modules cannot use")]
    Import(String),
    /// Not a component, or one that does not match the `wasm-module` world.
    #[error("not a usable component: {0:#}")]
    Invalid(wasmtime::Error),
}

/// Why a call gave no result. The text of a trap is logged and never part of this.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CallError {
    /// The component answered with a problem.
    #[error("the component refused the call with status {status}")]
    Refused {
        /// The HTTP status it chose.
        status: u16,
        /// The problem type it chose.
        type_uri: String,
        /// Its explanation.
        detail: Option<String>,
        /// Whether the call may have changed something before.
        changed: bool,
    },
    /// The arguments are longer than [`Limits::message`].
    #[error("the arguments are too long")]
    TooLarge,
    /// The call did not finish within [`Limits::time`], waiting included.
    #[error("the call took too long")]
    TimedOut,
    /// The component trapped, for example because it reached the memory limit.
    #[error("the component failed")]
    Failed,
}

/// What a finished call returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// The result of the action, as the component wrote it.
    pub result: String,
    /// The collections it may contain data of.
    pub seen: Seen,
}

/// Compiles components and lets the running ones yield.
#[derive(Debug, Clone)]
pub struct Host {
    engine: Engine,
    limits: Limits,
    exports: Arc<Semaphore>,
}

impl Host {
    /// A host whose components run within `limits`. It keeps one small thread while it, or a
    /// module that it loaded, exists.
    ///
    /// # Errors
    ///
    /// When this computer cannot run compiled components.
    pub fn new(limits: Limits) -> wasmtime::Result<Self> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        limits.bound(&mut config);
        let engine = Engine::new(&config)?;
        let ticking = engine.weak();
        std::thread::Builder::new()
            .name("wasm-ticks".to_owned())
            .spawn(move || {
                while let Some(engine) = ticking.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    std::thread::sleep(TICK);
                }
            })?;
        Ok(Self {
            engine,
            exports: Arc::new(Semaphore::new(limits.exports)),
            limits,
        })
    }

    /// Compiles `bytes`. This takes processor time in proportion to the file, so call it at
    /// startup, not in a request.
    ///
    /// # Errors
    ///
    /// See [`LoadError`].
    pub fn load(&self, bytes: &[u8]) -> Result<Loaded, LoadError> {
        if bytes.len() > self.limits.component {
            return Err(LoadError::TooLarge {
                size: bytes.len(),
                limit: self.limits.component,
            });
        }
        let component = Component::from_binary(&self.engine, bytes).map_err(LoadError::Invalid)?;
        let mut linker = Linker::<State>::new(&self.engine);
        WasmModule::add_to_linker::<_, state::Access>(&mut linker, |state| state)
            .map_err(LoadError::Invalid)?;
        let instance = linker.instantiate_pre(&component).map_err(|error| {
            // Name what is missing: the author needs it, and a wrong type has no such name.
            component
                .component_type()
                .imports(&self.engine)
                .map(|(name, _)| name)
                .find(|name| !offered(name))
                .map_or(LoadError::Invalid(error), |name| {
                    LoadError::Import(name.to_owned())
                })
        })?;
        Loaded::new(self, instance)
    }
}

/// Whether the `wasm-module` world has an interface of this name, in any version.
fn offered(import: &str) -> bool {
    let name = import.split_once('@').map_or(import, |(name, _)| name);
    [
        "stube:core/call-context",
        "stube:core/mcp-types",
        "stube:core/records",
        "stube:core/types",
    ]
    .contains(&name)
}

/// A compiled component. Clones share its limit of calls at once.
#[derive(Clone)]
pub struct Loaded {
    module: WasmModulePre<State>,
    engine: Engine,
    limits: Limits,
    running: Arc<Semaphore>,
    exports: Arc<Semaphore>,
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loaded").finish_non_exhaustive()
    }
}

impl Loaded {
    fn new(host: &Host, instance: InstancePre<State>) -> Result<Self, LoadError> {
        Ok(Self {
            module: WasmModulePre::new(instance).map_err(LoadError::Invalid)?,
            engine: host.engine.clone(),
            running: Arc::new(Semaphore::new(host.limits.calls)),
            exports: Arc::clone(&host.exports),
            limits: host.limits.clone(),
        })
    }

    /// Runs `action` in a fresh instance, so nothing stays from one call to the next. The
    /// component reaches Records only as `caller`.
    ///
    /// # Errors
    ///
    /// See [`CallError`].
    pub async fn call(
        &self,
        caller: Caller,
        action: &str,
        arguments: &str,
    ) -> Result<Output, CallError> {
        if arguments.len() > self.limits.message {
            return Err(CallError::TooLarge);
        }
        let run = async {
            // The semaphore is never closed.
            let _running = self
                .running
                .acquire()
                .await
                .map_err(wasmtime::Error::from)?;
            let mut store = self.store(Some(caller));
            let module = self.module.instantiate_async(&mut store).await?;
            let call = store.data_mut().begin()?;
            let answer = module
                .stube_core_mcp_handler()
                .call_call_tool(&mut store, call, action, arguments)
                .await?;
            Ok::<_, wasmtime::Error>((answer, store.into_data()))
        };
        match tokio::time::timeout(self.limits.time, run).await {
            Ok(Ok((Ok(result), state))) => Ok(Output {
                result,
                seen: state.seen,
            }),
            Ok(Ok((Err(problem), state))) => Err(CallError::Refused {
                changed: state.changed,
                status: problem.status,
                type_uri: problem.type_uri,
                detail: problem.detail,
            }),
            Ok(Err(error)) => {
                tracing::warn!(action, error = %format!("{error:#}"), "a component failed");
                Err(CallError::Failed)
            }
            Err(_) => Err(CallError::TimedOut),
        }
    }

    /// Asks the component what it offers, without a member. The error is for the operator.
    async fn tools(&self) -> Result<Vec<Tool>, String> {
        let run = async {
            let mut store = self.store(None);
            let module = self.module.instantiate_async(&mut store).await?;
            module.stube_core_guest().call_tools(&mut store).await
        };
        match tokio::time::timeout(self.limits.time, run).await {
            Ok(tools) => tools.map_err(|error| format!("{error:#}")),
            Err(_) => Err(CallError::TimedOut.to_string()),
        }
    }

    fn store(&self, caller: Option<Caller>) -> Store<State> {
        let mut store = Store::new(
            &self.engine,
            State::new(caller, Arc::clone(&self.exports), self.limits.memory),
        );
        store.limiter(State::budget);
        store.set_hostcall_fuel(self.limits.message);
        // Wasmtime's own yield asks to run again at once, and tokio then looks at timers and
        // connections only every 61st time. `yield_now` lets it look each time.
        store.epoch_deadline_callback(|_| {
            Ok(UpdateDeadline::YieldCustom(
                1,
                Box::pin(tokio::task::yield_now()),
            ))
        });
        store
    }
}
