use std::path::PathBuf;
use std::sync::Arc;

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

use super::{Permission, is_harmless};

/// The mode in which an agent asks before it does something.
const ASKS_FIRST: &str = "default";

pub struct Setup {
    pub agent: AcpAgentConfig,
    /// Where it works, as a real path.
    pub copy: PathBuf,
    /// Gives the agent knockon's own answers about the code.
    pub knockon: PathBuf,
}

pub enum Order {
    Say(String),
    Stop,
}

pub enum Event {
    Ready {
        name: String,
    },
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
    Client
        .v1()
        .on_receive_notification(
            async move |notification: SessionNotification, _| {
                let _ = updates
                    .send(Event::Update(Box::new(notification.update)))
                    .await;
                Ok(())
            },
            on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _| {
                let permission = Permission::new(&request, move |response| {
                    let _ = responder.respond(response);
                });
                let permission = if is_harmless(&request, &copy) {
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
                let session = start(&setup, &connection, &events).await?;
                while let Ok(order) = orders.recv().await {
                    match order {
                        Order::Say(text) => say(text, &session, &connection, &events)?,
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

async fn start(
    setup: &Setup,
    connection: &ConnectionTo<Agent>,
    events: &Sender<Event>,
) -> Result<SessionId, Error> {
    let ourselves = Implementation::new("knockon", env!("CARGO_PKG_VERSION"));
    let hello = InitializeRequest::new(ProtocolVersion::V1).client_info(ourselves);
    let hello = connection.send_request(hello).block_task().await?;
    let knockon = McpServerStdio::new("knockon", &setup.knockon)
        .args(vec!["mcp".to_owned(), setup.copy.display().to_string()]);
    let request = NewSessionRequest::new(&setup.copy).mcp_servers(vec![McpServer::Stdio(knockon)]);
    let session = connection.send_request(request).block_task().await?;
    ask_first(&session, connection).await?;
    let name = hello
        .agent_info
        .map(|agent| agent.title.unwrap_or(agent.name));
    let name = name.unwrap_or_else(|| "Agent".to_owned());
    let _ = events.send(Event::Ready { name }).await;
    Ok(session.session_id)
}

/// The user's own settings may start an agent in a mode that never asks.
async fn ask_first(
    session: &NewSessionResponse,
    connection: &ConnectionTo<Agent>,
) -> Result<(), Error> {
    let Some(modes) = &session.modes else {
        return Ok(());
    };
    let is_offered = |mode: &str| {
        let mut offered = modes.available_modes.iter();
        offered.any(|offer| &*offer.id.0 == mode)
    };
    if &*modes.current_mode_id.0 == ASKS_FIRST || !is_offered(ASKS_FIRST) {
        return Ok(());
    }
    let request = SetSessionModeRequest::new(session.session_id.clone(), ASKS_FIRST);
    connection
        .send_request(request)
        .block_task()
        .await
        .map(drop)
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
