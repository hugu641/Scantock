//! WebSocket temps réel : diffuse les événements à tous les appareils connectés.

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use scantock_core::modeles::Utilisateur;

use crate::auth::Auth;
use crate::etat::{Etat, Evenement};

/// Point d'entrée `GET /api/v1/ws?jeton=…`.
pub async fn ws(ws: WebSocketUpgrade, State(etat): State<Etat>, Auth(u): Auth) -> Response {
    ws.on_upgrade(move |socket| gerer(socket, etat, u))
}

/// L'événement concerne-t-il un emplacement que l'utilisateur peut voir ?
/// (Les comptes à accès complet reçoivent tout.)
async fn autorise(etat: &Etat, u: &Utilisateur, e: &Evenement) -> bool {
    if u.portee().is_none() {
        return true;
    }
    let emplacement =
        |id: i64| async move { etat.base.produit(id).await.ok().map(|p| p.emplacement_id) };
    match e {
        Evenement::Produit(p) => u.peut_voir(p.emplacement_id),
        Evenement::Mouvement(m) => match m.produit_id {
            Some(id) => emplacement(id).await.is_some_and(|e| u.peut_voir(e)),
            None => false,
        },
        Evenement::AlerteStock { produit_id, .. } => emplacement(*produit_id)
            .await
            .is_some_and(|e| u.peut_voir(e)),
        _ => true,
    }
}

/// Sérialise un événement en message texte.
fn texte(e: &Evenement) -> Option<Message> {
    serde_json::to_string(e)
        .ok()
        .map(|s| Message::Text(s.into()))
}

async fn gerer(socket: WebSocket, etat: Etat, mut u: Utilisateur) {
    let nom = u.nom.clone();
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
                    Ok(e) => {
                        // Les droits ont pu changer : on relit le compte.
                        if matches!(e, Evenement::Utilisateurs) {
                            if let Ok(frais) = etat.base.utilisateur(u.id).await {
                                u = frais;
                            }
                        }
                        if autorise(&etat, &u, &e).await {
                            texte(&e)
                        } else if let Evenement::Produit(p) = &e {
                            // Article sorti de vos emplacements : on le retire de l'affichage.
                            texte(&Evenement::ProduitSupprime { id: p.id })
                        } else {
                            None
                        }
                    }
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
