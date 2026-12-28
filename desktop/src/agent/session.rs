use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, Implementation, InitializeRequest, McpServer, McpServerStdio,
    NewSessionRequest, NewSessionResponse, PromptRequest, RequestPermissionRequest, SessionId,
    SessionNotification, SessionUpdate, SetSessionModeRequest, StopReason, TextContent,
};
use agent_client_protocol::{
    AcpAgent, AcpAgentConfig, Agent, Client, Error, on_receive_notification, on_receive_request,
};
use gpui_kit::base::async_util::{Receiver, Sender};

use super::mode::ASKS_FIRST;
use super::{Modes, Permission, is_harmless, is_our_tool};

pub struct Setup {
    pub agent: AcpAgentConfig,
    /// Where it works, as a real path.
    pub copy: PathBuf,
    /// What that is a copy of. Both share one engine.
    pub project: PathBuf,
    /// Gives the agent knockon's own answers about the code.
    pub knockon: PathBuf,
    /// The id of the mode to start in.
    pub mode: String,
}

pub enum Order {
    Say(String),
    /// Goes on in the mode with this id.
    Switch(String),
    Stop,
}

pub enum Event {
    Ready {
        name: String,
    },
    Modes(Modes),
    /// The agent is in the mode with this id now.
    Switched(String),
    /// It stays in the mode that it had, and why.
    NotSwitched(String),
    Update(Box<SessionUpdate>),
    Asks(Permission),
    Finished(StopReason),
    /// The agent is gone, and why if that wasn't wanted.
    Ended(Option<String>),
}

/// Runs an agent until nobody gives orders any more.
pub async fn run(setup: Setup, orders: Receiver<Order>, events: Sender<Event>) {
    let result = talk(setup, orders, events.clone()).await;
    let reason = result.err().map(|error| in_words(&error));
    let _ = events.send(Event::Ended(reason)).await;
}

async fn talk(setup: Setup, orders: Receiver<Order>, events: Sender<Event>) -> Result<(), Error> {
    let (updates, questions) = (events.clone(), events.clone());
    let copy: Arc<_> = setup.copy.clone().into();
    let mode = InEffect::default();
    let heard = mode.clone();
    Client
        .v1()
        .on_receive_notification(
            async move |notification: SessionNotification, _| {
                let event = match notification.update {
                    SessionUpdate::CurrentModeUpdate(now) => {
                        let mode = now.current_mode_id.0.to_string();
                        heard.set(mode.clone());
                        Event::Switched(mode)
                    }
                    update => Event::Update(Box::new(update)),
                };
                let _ = updates.send(event).await;
                Ok(())
            },
            on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _| {
                let permission = Permission::new(&request, move |response| {
                    let _ = responder.respond(response);
                });
                let permission = if is_harmless(&request, &copy) || is_our_tool(&request) {
                    permission.allow()
                } else {
                    Err(permission)
                };
                if let Err(permission) = permission {
                    let _ = questions.send(Event::Asks(permission)).await;
                }
                Ok(())
            },
            on_receive_request!(),
        )
        .connect_with(
            AcpAgent::new(setup.agent.clone()),
            async move |connection: ConnectionTo<Agent>| {
                let session = start(&setup, &mode, &connection, &events).await?;
                while let Ok(order) = orders.recv().await {
                    match order {
                        Order::Say(text) => say(text, &session, &connection, &events)?,
                        Order::Switch(id) => switch(id, &mode, &session, &connection, &events)?,
                        Order::Stop => {
                            connection
                                .send_notification(CancelNotification::new(session.clone()))?;
                        }
                    }
                }
                Ok(())
            },
        )
        .await
}

/// The mode that the agent is really in. It may choose another than the one it was asked for,
/// and says so before it answers.
#[derive(Clone, Default)]
struct InEffect(Arc<Mutex<String>>);

impl InEffect {
    fn set(&self, mode: String) -> String {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut now, mode)
    }

    fn get(&self) -> String {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }
}

async fn start(
    setup: &Setup,
    mode: &InEffect,
    connection: &ConnectionTo<Agent>,
    events: &Sender<Event>,
) -> Result<SessionId, Error> {
    let ourselves = Implementation::new("knockon", env!("CARGO_PKG_VERSION"));
    let hello = InitializeRequest::new(ProtocolVersion::V1).client_info(ourselves);
    let hello = connection.send_request(hello).block_task().await?;
    let knockon = McpServerStdio::new("knockon", &setup.knockon).args(vec![
        "mcp".to_owned(),
        setup.copy.display().to_string(),
        "--copy-of".to_owned(),
        setup.project.display().to_string(),
    ]);
    let request = NewSessionRequest::new(&setup.copy).mcp_servers(vec![McpServer::Stdio(knockon)]);
    let session = connection.send_request(request).block_task().await?;
    let modes = begin_in(&setup.mode, mode, &session, connection).await?;
    if let Some(modes) = modes {
        let _ = events.send(Event::Modes(modes)).await;
    }
    let name = hello
        .agent_info
        .map(|agent| agent.title.unwrap_or(agent.name));
    let name = name.unwrap_or_else(|| "Agent".to_owned());
    let _ = events.send(Event::Ready { name }).await;
    Ok(session.session_id)
}

/// The user's own settings may start an agent in a mode that never asks.
async fn begin_in(
    wanted: &str,
    in_effect: &InEffect,
    session: &NewSessionResponse,
    connection: &ConnectionTo<Agent>,
) -> Result<Option<Modes>, Error> {
    let Some(modes) = &session.modes else {
        return Ok(None);
    };
    let mut modes = Modes::of(modes);
    in_effect.set(modes.current.clone());
    let mut wanted = [wanted, ASKS_FIRST].into_iter();
    let Some(wanted) = wanted.find(|mode| modes.is_offered(mode)) else {
        return Ok(Some(modes));
    };
    if modes.current != wanted {
        let request = SetSessionModeRequest::new(session.session_id.clone(), wanted.to_owned());
        in_effect.set(wanted.to_owned());
        connection.send_request(request).block_task().await?;
        modes.current = in_effect.get();
    }
    Ok(Some(modes))
}

fn switch(
    id: String,
    in_effect: &InEffect,
    session: &SessionId,
    connection: &ConnectionTo<Agent>,
    events: &Sender<Event>,
) -> Result<(), Error> {
    let request = SetSessionModeRequest::new(session.clone(), id.clone());
    let (in_effect, events) = (in_effect.clone(), events.clone());
    let before = in_effect.set(id);
    connection
        .send_request(request)
        .on_receiving_result(async move |response| {
            let event = match response {
                Ok(_) => Event::Switched(in_effect.get()),
                Err(error) => {
                    in_effect.set(before);
                    Event::NotSwitched(in_words(&error))
                }
            };
            let _ = events.send(event).await;
            Ok(())
        })
}

fn say(
    text: String,
    session: &SessionId,
    connection: &ConnectionTo<Agent>,
    events: &Sender<Event>,
) -> Result<(), Error> {
    let text = ContentBlock::Text(TextContent::new(text));
    let request = PromptRequest::new(session.clone(), vec![text]);
    let events = events.clone();
    // Waiting here would keep the next order from being heard.
    connection
        .send_request(request)
        .on_receiving_result(async move |response| {
            let _ = events.send(Event::Finished(response?.stop_reason)).await;
            Ok(())
        })
}

fn in_words(error: &Error) -> String {
    match &error.data {
        Some(data) => format!("{}: {data}", error.message),
        None => error.message.clone(),
    }
}
