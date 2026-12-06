//! Where the work of the AI goes.
//!
//! [ADR-0013] says two things that this module is the answer to:
//!
//! - **the routing lives in one place**, not in the callers. A caller asks for
//!   "an embedding" or "a completion" or "an answer", and this module says
//!   where that work goes. Changing a policy changes one file.
//! - **the privacy mark decides whether the work may leave the machine**. The
//!   mark is written on the context snapshot by whoever built it
//!   ([ADR-0014] §5); this module only reads it and does not guess.
//!
//! ## What an endpoint is
//!
//! An endpoint is **where the data goes**, not where the program is. A server
//! on `127.0.0.1` keeps the data on the machine; the same server on a host
//! across the city does not. This distinction is not theory: Ollama serves
//! the same models from `localhost` and from its own cloud under a name that
//! differs by a suffix, and a policy that looks at the provider name instead
//! of the address sends the code out while believing it does not.
//!
//! The agent endpoint is a special case: it is a program on this machine, but
//! **what the model behind it is, the editor cannot see**. So the agent is
//! counted as *may leave* unless the user says it is local
//! (`CODEWEAVER_AGENT_LOCAL=1`). Guessing the other way would make the whole
//! promise worth nothing.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md
//! [ADR-0014]: ../../../docs/adr/0014-context-builder.md

use std::fmt;

/// The variable that says the agent endpoint is on this machine.
pub const AGENT_LOCAL: &str = "CODEWEAVER_AGENT_LOCAL";

/// What the work is for.
///
/// The category is the first of the four inputs of the routing table in
/// ADR-0013 §2: the same model is the right one for one task and the wrong
/// one for another. A completion has to answer inside 300 ms, so it wants the
/// model that is nearest; an index wants the model that is cheapest per
/// thousand blocks; a question wants the model that is smartest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Task {
    /// The text of the line being written.
    Completion,
    /// The vectors of the blocks of the project.
    Embedding,
    /// An answer about the place: the selection, the changes, the terminal.
    Question,
}

impl Task {
    /// The name of the category, for the log and for the panel.
    pub fn name(self) -> &'static str {
        match self {
            Task::Completion => "completion",
            Task::Embedding => "embedding",
            Task::Question => "question",
        }
    }

    /// Whether the work of this kind takes the machine for a long time.
    ///
    /// A completion has to answer within 300 ms, so it is light. An index
    /// reads the whole project and a question may run a big model for
    /// seconds: both are heavy, and a machine on the battery is not given
    /// them ([ADR-0013] §2).
    pub fn is_heavy(self) -> bool {
        match self {
            Task::Completion => false,
            Task::Embedding | Task::Question => true,
        }
    }
}

impl fmt::Display for Task {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Where the data of an endpoint ends up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// On this machine.
    Local,
    /// Somewhere else.
    Remote,
}

impl Placement {
    /// The name of the place, for the log and for the panel.
    pub fn name(self) -> &'static str {
        match self {
            Placement::Local => "local",
            Placement::Remote => "remote",
        }
    }
}

impl fmt::Display for Placement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Whether the data may leave the machine.
///
/// This is the mark of [ADR-0014] §5, read and not guessed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Privacy {
    /// The data may be sent wherever the routing sends it.
    MayLeave,
    /// The data must not leave this machine.
    LocalOnly,
}

/// How big the model of a route is.
///
/// The size decides whether the model fits on this machine, which is the
/// third input of the routing table of [ADR-0013] §2: a model of at most
/// three billion parameters takes about two gigabytes when it is quantized,
/// and a bigger one does not fit on a machine with four gigabytes of memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// At most three billion parameters.
    Tiny,
    /// More than that.
    Large,
}

impl Scale {
    /// How much memory the model of this size wants, in bytes.
    ///
    /// The number is a rough one: the weights when they are quantized to
    /// four bits, and a little more for the rest of the work.
    pub fn memory_wanted(self) -> u64 {
        match self {
            Scale::Tiny => 2 * GIB,
            Scale::Large => 8 * GIB,
        }
    }

    /// The size of a model, from the name of it.
    ///
    /// The name of a model says how big it is more often than not:
    /// `qwen2.5-coder:7b` is seven billion parameters, `gemma3:1b` is one.
    /// A name that says nothing is taken to be tiny: a model that is not known
    /// to be big should not be turned down, because turning it down would
    /// take a route away that the person asked for.
    pub fn of_model(model: &str) -> Scale {
        match the_size_in_the_name(model) {
            Some(billions) if billions > 3 => Scale::Large,
            _ => Scale::Tiny,
        }
    }
}

/// A gigabyte, in bytes.
const GIB: u64 = 1024 * 1024 * 1024;

/// How many billions of parameters the name of a model says it has.
///
/// The name of a model carries the number like this: `7b`, `13B`, `1.5b`. The
/// number that is found is the last one, because a name may carry more than
/// one (`llama-3.1-8b` says 3.1 and 8, and the size of the model is 8).
fn the_size_in_the_name(model: &str) -> Option<f64> {
    let bytes: Vec<char> = model.chars().collect();
    let mut found: Option<f64> = None;
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == '.') {
            index += 1;
        }
        let number: String = bytes[start..index].iter().collect();
        // The number is the size of the model only when a `b` follows it.
        if index < bytes.len() && (bytes[index] == 'b' || bytes[index] == 'B') {
            if let Ok(value) = number.parse::<f64>() {
                found = Some(value);
            }
            index += 1;
        }
    }
    found
}

/// What the machine is like right now.
///
/// This is the fourth input of the routing table of [ADR-0013] §2: how much
/// memory is free, whether the machine runs on the battery, and whether the
/// backend is there at all. The router reads it and does not go looking for
/// the numbers itself: the machine is asked once, and the answer is put in
/// here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    /// How much of the memory of the device is free, in bytes.
    ///
    /// It is `None` when the machine does not say: then nothing is turned
    /// down for a lack of memory, because the router does not guess.
    pub memory_free: Option<u64>,
    /// Whether the machine runs on the battery.
    ///
    /// A machine on the battery is not given the heavy work: the work would
    /// make the machine slow and would take the battery away.
    pub on_battery: bool,
    /// Whether the backend of the machine is there at all.
    ///
    /// It is false when there is no device to run a model on: then a route
    /// that runs a model here is not a route.
    pub backend_available: bool,
}

impl Default for Device {
    /// The machine that says nothing wrong.
    ///
    /// The memory is unknown, the machine is not on the battery, and the
    /// backend is there. A machine that knows better says so; a machine that
    /// knows nothing is not turned down.
    fn default() -> Self {
        Self {
            memory_free: None,
            on_battery: false,
            backend_available: true,
        }
    }
}

/// One way of doing a kind of work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The kind of work this route does.
    pub task: Task,
    /// Where the data of this route ends up.
    pub placement: Placement,
    /// The endpoint: an address, or the name of a program.
    pub endpoint: String,
    /// The model the endpoint should use.
    pub model: String,
    /// How big the model of this route is.
    pub scale: Scale,
    /// How much memory this route wants on this machine, in bytes.
    ///
    /// It is zero when the work does not happen here: the model behind an
    /// address on another machine does not use the memory of this one, and
    /// the vector that is worked out in the process needs none.
    pub memory_wanted: u64,
}

impl Route {
    /// A route that runs a model on this machine.
    pub fn local(task: Task, endpoint: &str, model: &str) -> Self {
        Self::at(task, endpoint, model, Placement::Local)
    }

    /// A route that sends the work somewhere else.
    pub fn remote(task: Task, endpoint: &str, model: &str) -> Self {
        Self::at(task, endpoint, model, Placement::Remote)
    }

    /// A route that goes to an address.
    ///
    /// Where the data ends up is said by the address and not by the name of
    /// the service: `placement_of` reads the address.
    pub fn at(task: Task, endpoint: &str, model: &str, placement: Placement) -> Self {
        let scale = Scale::of_model(model);
        // A model that runs somewhere else does not take the memory of this
        // machine.
        let memory_wanted = match placement {
            Placement::Remote => 0,
            Placement::Local => scale.memory_wanted(),
        };
        Self {
            task,
            placement,
            endpoint: endpoint.to_owned(),
            model: model.to_owned(),
            scale,
            memory_wanted,
        }
    }

    /// A route that is worked out in the process.
    ///
    /// It needs nothing from the machine: it is the way out of the embedding
    /// that always works, even when the model is somewhere else.
    pub fn in_process(task: Task, model: &str) -> Self {
        Self {
            task,
            placement: Placement::Local,
            endpoint: "process".to_owned(),
            model: model.to_owned(),
            scale: Scale::Tiny,
            memory_wanted: 0,
        }
    }

    /// The line the log writes about this route.
    pub fn describe(&self) -> String {
        format!(
            "{} -> {} ({}, {})",
            self.task, self.endpoint, self.placement, self.model
        )
    }
}

/// Why no route was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteError {
    /// Nothing serves this kind of work.
    NoRoute {
        /// The kind of work that was asked for.
        task: Task,
    },
    /// The only way out is not on this machine, and the data must not leave.
    NotLocal {
        /// The kind of work that was asked for.
        task: Task,
        /// The endpoint that would have been used.
        endpoint: String,
    },
    /// There is no device to run the model on.
    NoBackend {
        /// The kind of work that was asked for.
        task: Task,
        /// The endpoint that would have been used.
        endpoint: String,
    },
    /// The model does not fit in the memory that is free.
    DoesNotFit {
        /// The kind of work that was asked for.
        task: Task,
        /// The endpoint that would have been used.
        endpoint: String,
        /// How much memory the model wants, in bytes.
        wanted: u64,
        /// How much memory is free, in bytes.
        free: u64,
    },
    /// The machine runs on the battery, and the work is too heavy for it.
    OnBattery {
        /// The kind of work that was asked for.
        task: Task,
        /// The endpoint that would have been used.
        endpoint: String,
    },
}

impl fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RouteError::NoRoute { task } => {
                write!(formatter, "没有端点能做 {task} 这件事")
            }
            RouteError::NotLocal { task, endpoint } => write!(
                formatter,
                "{task} 这件事只能交给 {endpoint}，而它不在本机内"
            ),
            RouteError::NoBackend { task, endpoint } => write!(
                formatter,
                "{task} 这件事要 {endpoint} 上的模型，可这台机器上没有能跑它的设备"
            ),
            RouteError::DoesNotFit {
                task,
                endpoint,
                wanted,
                free,
            } => write!(
                formatter,
                "{task} 这件事要 {endpoint} 上的模型，它要 {} 字节的显存，而空闲的只有 {} 字节",
                wanted, free
            ),
            RouteError::OnBattery { task, endpoint } => write!(
                formatter,
                "{task} 这件事要 {endpoint} 上的模型，而机器正在用电池"
            ),
        }
    }
}

impl std::error::Error for RouteError {}

/// How much a reason is worth when several routes are turned down.
///
/// The reason that says the most is the one that is given: a machine that is
/// on the battery and out of memory is told about the memory first, because
/// that is the one that has to be fixed.
fn how_much_a_reason_is_worth(error: &RouteError) -> u8 {
    match error {
        RouteError::NoRoute { .. } => 0,
        RouteError::NotLocal { .. } => 1,
        RouteError::NoBackend { .. } => 2,
        RouteError::OnBattery { .. } => 3,
        RouteError::DoesNotFit { .. } => 4,
    }
}

/// The endpoints the person configured.
///
/// The settings of the person come first: what the person wrote down is
/// what they meant. The environment is the way for the scripts that cannot
/// open the settings of the editor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Configured {
    /// Where the embedding model is.
    pub embedding_url: Option<String>,
    /// Which embedding model the server should use.
    pub embedding_model: Option<String>,
    /// Where the completion model is.
    pub completion_url: Option<String>,
    /// Which completion model the server should use.
    pub completion_model: Option<String>,
}

impl Configured {
    /// The endpoints that are not empty.
    fn embedding_endpoint(&self) -> Option<&str> {
        self.embedding_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
    }

    /// The endpoints that are not empty.
    fn completion_endpoint(&self) -> Option<&str> {
        self.completion_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
    }
}

/// The routing table.
///
/// The table is **configuration**, and the order in it is the order of
/// preference: the first route of a kind of work that is allowed is the one
/// that is used. What the user configured comes first, so nothing changes for
/// them by the mere existence of this table; the routes behind it are the
/// fallbacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Router {
    routes: Vec<Route>,
}

impl Router {
    /// A table with nothing in it: nothing can be done.
    pub fn empty() -> Self {
        Self::default()
    }

    /// A table with the given routes, in the order of preference.
    pub fn of(routes: Vec<Route>) -> Self {
        Self { routes }
    }

    /// The table the environment asks for.
    ///
    /// It is the table of the environment with nothing of the person in
    /// front of it: what the person configured comes first in
    /// [`Router::from_env_and`].
    pub fn from_env() -> Self {
        Self::from_env_and(&Configured::default())
    }

    /// The table the environment asks for, with what the person configured in
    /// front of it.
    ///
    /// What the person wrote down comes first: it is the answer to the
    /// question they were asked. The environment is behind it, so a machine
    /// that sets the variables still works, and a person who changed the
    /// settings still means what they wrote.
    ///
    /// Three kinds of work, three places to look:
    ///
    /// - the **embedding** endpoint (`CODEWEAVER_EMBEDDING_URL`); the vector
    ///   that is worked out in the process is always there as the fallback,
    ///   and it is always local;
    /// - the **completion** endpoint (`CODEWEAVER_COMPLETION_URL`); there is
    ///   no fallback, because code cannot be worked out without a model;
    /// - the **agent** endpoint (`CODEWEAVER_ACP_COMMAND`), which answers the
    ///   questions about the place.
    pub fn from_env_and(configured: &Configured) -> Self {
        let mut routes: Vec<Route> = Vec::new();
        // What the person configured comes first, in the order of the kinds of
        // work: the one that is found first is the one that is used.
        if let Some(url) = configured.embedding_endpoint() {
            let model = configured
                .embedding_model
                .as_deref()
                .map(str::trim)
                .filter(|model| !model.is_empty())
                .unwrap_or(crate::DEFAULT_MODEL)
                .to_owned();
            routes.push(Route {
                task: Task::Embedding,
                placement: placement_of(url),
                endpoint: url.to_owned(),
                model,
            });
        }
        if let Some(url) = configured.completion_endpoint() {
            let model = configured
                .completion_model
                .as_deref()
                .map(str::trim)
                .filter(|model| !model.is_empty())
                .unwrap_or(crate::completion::DEFAULT_MODEL)
                .to_owned();
            routes.push(Route {
                task: Task::Completion,
                placement: placement_of(url),
                endpoint: url.to_owned(),
                model,
            });
        }
        if let Some(url) = endpoint_from_env(crate::EMBEDDING_URL) {
            let model = std::env::var(crate::EMBEDDING_MODEL)
                .ok()
                .filter(|model| !model.trim().is_empty())
                .unwrap_or_else(|| crate::DEFAULT_MODEL.to_owned());
            routes.push(Route {
                task: Task::Embedding,
                placement: placement_of(&url),
                endpoint: url,
                model,
            });
        }
        // The vector that is worked out in the process is the last resort of
        // the embedding, and it is on this machine: a private project can
        // always be indexed, even when the model is somewhere else.
        routes.push(Route::local(
            Task::Embedding,
            "process",
            crate::LEXICAL_MODEL,
        ));
        if let Some(url) = endpoint_from_env(crate::completion::COMPLETION_URL) {
            let model = std::env::var(crate::completion::COMPLETION_MODEL)
                .ok()
                .filter(|model| !model.trim().is_empty())
                .unwrap_or_else(|| crate::completion::DEFAULT_MODEL.to_owned());
            routes.push(Route {
                task: Task::Completion,
                placement: placement_of(&url),
                endpoint: url,
                model,
            });
        }
        if let Some(program) = endpoint_from_env(crate::AGENT_COMMAND) {
            routes.push(Route {
                task: Task::Question,
                // The program is on this machine; the model behind it is not
                // something the editor can see. So it counts as *may leave*
                // until the user says otherwise.
                placement: if the_agent_is_local() {
                    Placement::Local
                } else {
                    Placement::Remote
                },
                endpoint: program,
                model: crate::AGENT_MODEL.to_owned(),
            });
        }
        Self { routes }
    }

    /// Every route, in the order of preference.
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    /// The route that does this kind of work, when the data may leave.
    ///
    /// The first route of that kind of work is the one: what the user
    /// configured comes first, and the fallbacks are behind it.
    pub fn route(&self, task: Task) -> Result<&Route, RouteError> {
        self.routes
            .iter()
            .find(|route| route.task == task)
            .ok_or(RouteError::NoRoute { task })
    }

    /// The route that does this kind of work, when the data may not leave.
    ///
    /// Only the routes on this machine are allowed. When there is none, the
    /// answer is an error and not a remote route: the data must not leave,
    /// and a route that leaves is not a fallback, it is a leak.
    pub fn local_route(&self, task: Task) -> Result<&Route, RouteError> {
        let mut remote: Option<&Route> = None;
        for route in self.routes.iter().filter(|route| route.task == task) {
            match route.placement {
                Placement::Local => return Ok(route),
                Placement::Remote => {
                    if remote.is_none() {
                        remote = Some(route);
                    }
                }
            }
        }
        match remote {
            Some(route) => Err(RouteError::NotLocal {
                task,
                endpoint: route.endpoint.clone(),
            }),
            None => Err(RouteError::NoRoute { task }),
        }
    }

    /// The route for a kind of work, with the privacy mark taken into account.
    pub fn route_for(&self, task: Task, privacy: Privacy) -> Result<&Route, RouteError> {
        match privacy {
            Privacy::MayLeave => self.route(task),
            Privacy::LocalOnly => self.local_route(task),
        }
    }

    /// Whether the work may go this way.
    pub fn allows(&self, task: Task, privacy: Privacy) -> bool {
        self.route_for(task, privacy).is_ok()
    }

    /// The routes that do one kind of work.
    pub fn routes_of(&self, task: Task) -> Vec<&Route> {
        self.routes
            .iter()
            .filter(|route| route.task == task)
            .collect()
    }
}

/// The address the environment names, if it names one that is usable.
fn endpoint_from_env(variable: &str) -> Option<String> {
    std::env::var(variable)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Whether the user says the agent is on this machine.
fn the_agent_is_local() -> bool {
    let Ok(value) = std::env::var(AGENT_LOCAL) else {
        return false;
    };
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on" | "local"
    )
}

/// Where the data of an address ends up.
///
/// The address decides, not the name of the service: `127.0.0.1` is this
/// machine and `localhost` is this machine, and everything else is somewhere
/// else.
pub fn placement_of(address: &str) -> Placement {
    if is_loopback(address) {
        Placement::Local
    } else {
        Placement::Remote
    }
}

/// Whether an address points at this machine.
pub fn is_loopback(address: &str) -> bool {
    let after_scheme = match address.split_once("://") {
        Some((_, rest)) => rest,
        None => address,
    };
    let host_and_port = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    // The user name of an address with one is not the host.
    let host_and_port = match host_and_port.rsplit_once('@') {
        Some((_, rest)) => rest,
        None => host_and_port,
    };
    // The port is not the host either; an address in brackets is an address
    // of IPv6, and the brackets hold the whole thing.
    let host = if let Some(rest) = host_and_port.strip_prefix('[') {
        match rest.split_once(']') {
            Some((host, _)) => host,
            None => rest,
        }
    } else {
        match host_and_port.split_once(':') {
            Some((host, _)) => host,
            None => host_and_port,
        }
    };
    let host = host.trim().to_ascii_lowercase();
    host == "localhost" || host == "::1" || is_loopback_ipv4(&host)
}

/// Whether an address is one of the addresses of this machine.
///
/// The whole of `127.0.0.0/8` is this machine, and the four parts of the
/// address are read as four numbers: a name that only looks like one
/// (`127.0.0.1.evil.com`) is not one.
fn is_loopback_ipv4(host: &str) -> bool {
    let mut parts = host.split('.');
    let mut numbers = [0u32; 4];
    for number in &mut numbers {
        let Some(part) = parts.next() else {
            return false;
        };
        let Ok(value) = part.parse::<u32>() else {
            return false;
        };
        if value > 255 {
            return false;
        }
        *number = value;
    }
    if parts.next().is_some() {
        return false;
    }
    numbers[0] == 127
}

/// The privacy mark of a snapshot: local only when the snapshot says so.
pub fn privacy_of(local_only: bool) -> Privacy {
    if local_only {
        Privacy::LocalOnly
    } else {
        Privacy::MayLeave
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_on_this_machine_keeps_the_data_here() {
        assert_eq!(placement_of("http://127.0.0.1:11434/v1"), Placement::Local);
        assert_eq!(placement_of("http://localhost:8080/v1"), Placement::Local);
        assert_eq!(placement_of("http://[::1]:8080/v1"), Placement::Local);
        assert_eq!(placement_of("http://127.5.5.5:8080"), Placement::Local);
    }

    #[test]
    fn an_address_elsewhere_sends_the_data_away() {
        assert_eq!(
            placement_of("https://api.example.com/v1"),
            Placement::Remote
        );
        assert_eq!(
            placement_of("http://192.168.2.10:8080/v1"),
            Placement::Remote
        );
        // A name that only looks local is not local.
        assert_eq!(
            placement_of("http://localhost.evil.com/v1"),
            Placement::Remote
        );
        assert_eq!(
            placement_of("http://127.0.0.1.evil.com/v1"),
            Placement::Remote
        );
    }

    #[test]
    fn the_user_name_and_the_port_are_not_the_host() {
        assert_eq!(
            placement_of("http://user:pass@127.0.0.1:11434/v1"),
            Placement::Local
        );
        assert_eq!(placement_of("http://10.0.0.5:8080/v1"), Placement::Remote);
    }

    #[test]
    fn the_first_route_of_a_kind_of_work_is_the_one_that_is_used() {
        let router = Router::of(vec![
            Route::remote(Task::Embedding, "https://api.example.com", "big"),
            Route::local(Task::Embedding, "process", "lexical"),
        ]);
        let route = router.route(Task::Embedding).expect("there is a route");
        assert_eq!(route.endpoint, "https://api.example.com");
    }

    #[test]
    fn a_local_route_is_used_when_the_data_may_not_leave() {
        let router = Router::of(vec![
            Route::remote(Task::Embedding, "https://api.example.com", "big"),
            Route::local(Task::Embedding, "process", "lexical"),
        ]);
        let route = router
            .route_for(Task::Embedding, Privacy::LocalOnly)
            .expect("there is a local route");
        assert_eq!(route.endpoint, "process");
        assert_eq!(route.placement, Placement::Local);
    }

    #[test]
    fn a_remote_route_is_refused_when_the_data_may_not_leave() {
        let router = Router::of(vec![Route::remote(
            Task::Completion,
            "https://api.example.com",
            "big",
        )]);
        let error = router
            .route_for(Task::Completion, Privacy::LocalOnly)
            .expect_err("the data must not leave");
        assert_eq!(
            error,
            RouteError::NotLocal {
                task: Task::Completion,
                endpoint: "https://api.example.com".to_owned()
            }
        );
        assert!(!router.allows(Task::Completion, Privacy::LocalOnly));
    }

    #[test]
    fn a_kind_of_work_nobody_does_has_no_route() {
        let router = Router::of(vec![Route::local(Task::Embedding, "process", "lexical")]);
        assert_eq!(
            router.route(Task::Completion),
            Err(RouteError::NoRoute {
                task: Task::Completion
            })
        );
    }

    #[test]
    fn the_routes_of_a_kind_of_work_are_kept_in_the_order_of_preference() {
        let router = Router::of(vec![
            Route::local(Task::Embedding, "process", "lexical"),
            Route::remote(Task::Embedding, "https://api.example.com", "big"),
        ]);
        let routes = router.routes_of(Task::Embedding);
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].endpoint, "process");
        assert_eq!(routes[1].endpoint, "https://api.example.com");
    }

    #[test]
    fn the_privacy_mark_of_a_snapshot_is_read_and_not_guessed() {
        assert_eq!(privacy_of(true), Privacy::LocalOnly);
        assert_eq!(privacy_of(false), Privacy::MayLeave);
    }

    #[test]
    fn the_line_of_a_route_says_where_the_work_goes() {
        let route = Route::local(Task::Completion, "http://127.0.0.1:1234", "qwen");
        assert_eq!(
            route.describe(),
            "completion -> http://127.0.0.1:1234 (local, qwen)"
        );
    }
}
