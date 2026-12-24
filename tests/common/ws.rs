//! A websocket client for the tests.

use std::{net::SocketAddr, time::Duration};

use axum::http::StatusCode;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::{
    net::TcpStream,
    time::{Instant, timeout, timeout_at},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        http::{HeaderValue, header::COOKIE},
    },
};

/// Every receive fails after this instead of hanging.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// The client end of one of the websockets.
pub struct Ws(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Ws {
    /// Opens the websocket at `path`, e.g. `/api/ws/live`. Returns the status
    /// code if the upgrade is refused.
    pub async fn try_connect(
        address: SocketAddr,
        path: &str,
        cookie: Option<&str>,
    ) -> Result<Self, StatusCode> {
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .unwrap();
        if let Some(cookie) = cookie {
            request
                .headers_mut()
                .insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
        }
        let connected = timeout(TIMEOUT, connect_async(request))
            .await
            .expect("the handshake timed out");
        match connected {
            Ok((socket, _)) => Ok(Self(socket)),
            Err(tungstenite::Error::Http(response)) => {
                Err(StatusCode::from_u16(response.status().as_u16()).unwrap())
            }
            Err(e) => panic!("the handshake failed: {e}"),
        }
    }

    pub async fn connect(address: SocketAddr, path: &str, cookie: &str) -> Self {
        Self::try_connect(address, path, Some(cookie))
            .await
            .unwrap_or_else(|status| panic!("upgrade refused with {status}"))
    }

    pub async fn send_text(&mut self, text: &str) {
        timeout(TIMEOUT, self.0.send(Message::text(text.to_owned())))
            .await
            .expect("sending timed out")
            .unwrap();
    }

    pub async fn send(&mut self, message: Value) {
        self.send_text(&message.to_string()).await;
    }

    /// The next text message, parsed.
    async fn next_message(&mut self) -> Value {
        loop {
            let message = self
                .0
                .next()
                .await
                .expect("the socket closed")
                .expect("the socket failed");
            match message {
                Message::Text(text) => return serde_json::from_str(&text).unwrap(),
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("unexpected message {other:?}"),
            }
        }
    }

    /// The next message, for what takes longer than [`TIMEOUT`].
    pub async fn next_within(&mut self, limit: Duration) -> Value {
        timeout(limit, self.next_message())
            .await
            .unwrap_or_else(|_| panic!("no message within {limit:?}"))
    }

    /// The next message; fails after [`TIMEOUT`].
    pub async fn next(&mut self) -> Value {
        timeout(TIMEOUT, self.next_message())
            .await
            .expect("no message within 5 s")
    }

    /// Skips messages until one matches `matches`; fails after [`TIMEOUT`],
    /// listing the skipped messages.
    pub async fn wait_for(&mut self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + TIMEOUT;
        let mut skipped = vec![];
        loop {
            let Ok(message) = timeout_at(deadline, self.next_message()).await else {
                panic!("no {what} within 5 s, skipped: {skipped:#?}");
            };
            if matches(&message) {
                return message;
            }
            skipped.push(message);
        }
    }

    /// Controllers: skips state updates until one matches.
    pub async fn wait_state(&mut self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        self.wait_for(what, |m| m["type"] == "state" && matches(m))
            .await
    }

    /// Reads until the server closes the connection: the close code, if it
    /// sent one. Fails after [`TIMEOUT`].
    pub async fn closed(&mut self) -> Option<u16> {
        self.close_frame().await.map(|(code, _)| code)
    }

    /// Like [`Self::closed`], with the reason.
    pub async fn close_frame(&mut self) -> Option<(u16, String)> {
        timeout(TIMEOUT, async {
            loop {
                match self.0.next().await {
                    Some(Ok(Message::Close(frame))) => {
                        return frame.map(|f| (f.code.into(), f.reason.to_string()));
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => return None,
                }
            }
        })
        .await
        .expect("the socket wasn't closed within 5 s")
    }

    /// Reads, and so answers the pings, for `duration`: the pings that came.
    pub async fn read_for(&mut self, duration: Duration) -> usize {
        let deadline = Instant::now() + duration;
        let mut pings = 0;
        while let Ok(message) = timeout_at(deadline, self.0.next()).await {
            let message = message
                .expect("the socket closed")
                .expect("the socket failed");
            if let Message::Ping(_) = message {
                pings += 1;
            }
        }
        pings
    }

    pub async fn close(mut self) {
        timeout(TIMEOUT, self.0.close(None))
            .await
            .expect("closing timed out")
            .unwrap();
    }
}
