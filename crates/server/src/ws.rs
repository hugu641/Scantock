//! WebSocket temps réel : diffuse les événements à tous les appareils connectés.

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::auth::Auth;
use crate::etat::{Etat, Evenement};

/// Point d'entrée `GET /api/v1/ws?jeton=…`.
pub async fn ws(ws: WebSocketUpgrade, State(etat): State<Etat>, Auth(u): Auth) -> Response {
    ws.on_upgrade(move |socket| gerer(socket, etat, u.nom))
}

/// Sérialise un événement en message texte.
fn texte(e: &Evenement) -> Option<Message> {
    serde_json::to_string(e)
        .ok()
        .map(|s| Message::Text(s.into()))
}

async fn gerer(socket: WebSocket, etat: Etat, nom: String) {
    // Abonnement avant l'annonce : on ne rate aucun événement.
    let mut abonnement = etat.evenements.subscribe();
    let (mut envoi, mut reception) = socket.split();
    let bonjour = json!({ "type": "bonjour", "data": { "utilisateur": nom } }).to_string();
    if envoi.send(Message::Text(bonjour.into())).await.is_err() {
        return;
    }
    etat.client_connecte(1);
    tracing::debug!("client temps réel connecté ({nom})");

    // Ping régulier : détecte les connexions mortes (Wi-Fi coupé...).
    let mut battement = tokio::time::interval(Duration::from_secs(25));
    battement.tick().await;
    loop {
        tokio::select! {
            ev = abonnement.recv() => {
                let message = match ev {
                    Ok(e) => texte(&e),
                    // Client trop lent : on lui demande de tout recharger.
                    Err(RecvError::Lagged(_)) => texte(&Evenement::Recharger),
                    Err(RecvError::Closed) => break,
                };
                if let Some(m) = message {
                    if envoi.send(m).await.is_err() {
                        break;
                    }
                }
            }
            msg = reception.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) if t.as_str() == "ping" => {
                        if envoi.send(Message::Text("pong".into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            _ = battement.tick() => {
                if envoi.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
    etat.client_connecte(-1);
    tracing::debug!("client temps réel déconnecté ({nom})");
}
