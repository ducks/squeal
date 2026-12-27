use super::types::{Result, SqlError};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};
use tokio::sync::mpsc;

const SESSIONS: usize = 64;
const CHANNELS: usize = 256;
const MESSAGES: usize = 256;
static SESSION_ID: AtomicI32 = AtomicI32::new(1);

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Listen(String),
    Unlisten(Option<String>),
    Notify(String, String),
}

impl Command {
    pub(super) fn stage(self, commands: &mut Vec<Self>) -> Result<&'static str> {
        let tag = match &self {
            Self::Listen(_) => "LISTEN",
            Self::Unlisten(_) => "UNLISTEN",
            Self::Notify(channel, payload) => {
                if channel.is_empty() {
                    return Err(SqlError::new("22023", "channel name cannot be empty"));
                }
                if channel.len() >= 64 {
                    return Err(SqlError::new("22023", "channel name too long"));
                }
                if payload.len() >= 8000 {
                    return Err(SqlError::new("22023", "payload string too long"));
                }
                if commands.contains(&self) {
                    return Ok("NOTIFY");
                }
                "NOTIFY"
            }
        };
        if commands.len() >= MESSAGES {
            return Err(SqlError::new(
                "54000",
                "too many pending notification commands",
            ));
        }
        commands.push(self);
        Ok(tag)
    }
}

// All listeners of a message share its wire payload.
type Packet = Arc<[u8]>;
pub(crate) struct Endpoint {
    pub id: i32,
    sender: mpsc::Sender<Packet>,
    pub receiver: mpsc::Receiver<Packet>,
}

impl Default for Endpoint {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel(MESSAGES);
        Self {
            id: SESSION_ID.fetch_add(1, Ordering::Relaxed),
            sender,
            receiver,
        }
    }
}

struct Listener {
    channels: BTreeSet<String>,
    sender: mpsc::Sender<Packet>,
}

#[derive(Default)]
pub(super) struct Hub(BTreeMap<i32, Listener>);

pub(super) struct Delivery {
    channels: BTreeSet<String>,
    sends: Vec<(mpsc::OwnedPermit<Packet>, Packet)>,
}

impl Hub {
    pub fn usage(&self) -> f64 {
        let pending: usize = self
            .0
            .values()
            .filter(|l| !l.sender.is_closed())
            .map(|l| MESSAGES - l.sender.capacity())
            .sum();
        pending as f64 / (SESSIONS * MESSAGES) as f64
    }

    // The transaction owns the database lock. Reserve all queue slots before
    // publishing durable changes. Dropping the plan releases all reservations.
    pub fn prepare(&mut self, endpoint: &Endpoint, commands: Vec<Command>) -> Result<Delivery> {
        self.0.retain(|_, listener| !listener.sender.is_closed());
        let mut channels = self
            .0
            .get(&endpoint.id)
            .map(|l| l.channels.clone())
            .unwrap_or_default();
        let mut packets = Vec::new();
        for command in commands {
            match command {
                Command::Listen(name) => {
                    channels.insert(name);
                }
                Command::Unlisten(Some(name)) => {
                    channels.remove(&name);
                }
                Command::Unlisten(None) => channels.clear(),
                Command::Notify(channel, payload) => {
                    let mut packet = endpoint.id.to_be_bytes().to_vec();
                    packet.extend_from_slice(channel.as_bytes());
                    packet.push(0);
                    packet.extend_from_slice(payload.as_bytes());
                    packet.push(0);
                    packets.push((channel, Packet::from(packet)));
                }
            }
        }
        if channels.len() > CHANNELS
            || (!channels.is_empty()
                && !self.0.contains_key(&endpoint.id)
                && self.0.len() >= SESSIONS)
        {
            return Err(SqlError::new(
                "54000",
                "notification listener limit exceeded",
            ));
        }
        let mut sends = Vec::new();
        let mut reserve = |names: &BTreeSet<String>, sender: &mpsc::Sender<Packet>| -> Result<()> {
            for (name, packet) in &packets {
                if names.contains(name) {
                    match sender.clone().try_reserve_owned() {
                        Ok(slot) => sends.push((slot, packet.clone())),
                        Err(mpsc::error::TrySendError::Closed(_)) => break,
                        Err(mpsc::error::TrySendError::Full(_)) => {
                            return Err(SqlError::new("54000", "notification queue is full"));
                        }
                    }
                }
            }
            Ok(())
        };
        reserve(&channels, &endpoint.sender)?;
        for (id, listener) in &self.0 {
            if *id != endpoint.id {
                reserve(&listener.channels, &listener.sender)?;
            }
        }
        Ok(Delivery { channels, sends })
    }

    pub fn publish(&mut self, endpoint: &Endpoint, delivery: Delivery) {
        if delivery.channels.is_empty() {
            self.0.remove(&endpoint.id);
        } else {
            self.0.insert(
                endpoint.id,
                Listener {
                    channels: delivery.channels,
                    sender: endpoint.sender.clone(),
                },
            );
        }
        for (slot, packet) in delivery.sends {
            slot.send(packet);
        }
    }
}

#[tokio::test]
async fn full_listener_queue_aborts_all_deliveries_and_catalog_changes() {
    use super::{Database, Session, Value};
    let database = Arc::new(tokio::sync::Mutex::new(Database::memory()));
    let mut sender = Session::new(database.clone());
    let mut slow = Session::new(database.clone());
    let mut fast = Session::new(database);
    slow.query("LISTEN event").await.unwrap();
    sender.query("BEGIN").await.unwrap();
    for i in 0..MESSAGES {
        sender.query(&format!("NOTIFY event, '{i}'")).await.unwrap();
    }
    sender.query("COMMIT").await.unwrap();
    assert_eq!(slow.endpoint.receiver.len(), MESSAGES);
    fast.query("LISTEN event").await.unwrap();
    let (usage, _) = fast
        .query("SELECT pg_notification_queue_usage()")
        .await
        .unwrap();
    assert!(matches!(usage.rows[0][0], Value::Float8(n) if n.get() > 0.0));
    sender.query("BEGIN").await.unwrap();
    sender.query("CREATE TABLE pending (i int)").await.unwrap();
    sender
        .query("SELECT pg_notify('event', 'extra')")
        .await
        .unwrap();
    assert_eq!(sender.query("COMMIT").await.err().unwrap().code, "54000");
    assert_eq!(
        sender
            .query("SELECT * FROM pending")
            .await
            .err()
            .unwrap()
            .code,
        "42P01"
    );
    assert!(fast.endpoint.receiver.is_empty());
    drop(slow);
    sender.query("NOTIFY event").await.unwrap();
    assert_eq!(fast.endpoint.receiver.len(), 1);
}
