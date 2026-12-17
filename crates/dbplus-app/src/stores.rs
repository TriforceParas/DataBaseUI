//! App-wide data that several windows show: the saved connection profiles and the vault lists.
//!
//! Each store is an entity held in the [`Stores`] global. Views read it and `cx.observe` it; a
//! change made anywhere ends with a `reload`, which re-reads the list and notifies every observer.
//! A reload that finishes after a newer one has started is dropped, so the latest read wins.

use dbplus_core::models::{Connection, Credential, SshKey, TlsCertificate};
use gpui_kit::{App, AppContext as _, Context, Entity, Global};

use crate::services::Services;

struct Stores {
    connections: Entity<ConnectionStore>,
    vault: Entity<VaultStore>,
}

impl Global for Stores {}

/// Creates the stores and starts their first read. Part of `app::install_globals`.
pub fn install(cx: &mut App) {
    let connections = cx.new(|_| ConnectionStore::default());
    let vault = cx.new(|_| VaultStore::default());
    cx.set_global(Stores {
        connections: connections.clone(),
        vault: vault.clone(),
    });
    connections.update(cx, |store, cx| store.reload(cx));
    vault.update(cx, |store, cx| store.reload(cx));
}

/// The saved connection profiles, as `list_connections` returns them.
#[derive(Default)]
pub struct ConnectionStore {
    connections: Vec<Connection>,
    reads: u64,
}

impl ConnectionStore {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Stores>().connections.clone()
    }

    /// Re-reads the profiles; call after anything that adds, changes or removes one.
    pub fn refresh(cx: &mut App) {
        Self::global(cx).update(cx, |store, cx| store.reload(cx));
    }

    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let task = cx.global::<Services>().backend.call(|state| async move {
            dbplus_core::ops::connection::list_connections(&state).await
        });
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.reads != read {
                    return;
                }
                match result {
                    Ok(connections) => {
                        this.connections = connections;
                        cx.notify();
                    }
                    Err(error) => log::error!("Could not list connections: {error}"),
                }
            });
        })
        .detach();
    }
}

/// Vault metadata (never secrets): credentials, SSH keys and TLS profiles.
#[derive(Default)]
pub struct VaultStore {
    credentials: Vec<Credential>,
    ssh_keys: Vec<SshKey>,
    tls_certificates: Vec<TlsCertificate>,
    /// Why the last read failed; the lists keep their previous contents.
    error: Option<String>,
    reads: u64,
}

impl VaultStore {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Stores>().vault.clone()
    }

    /// Re-reads the lists; call after anything that adds or removes a vault item.
    pub fn refresh(cx: &mut App) {
        Self::global(cx).update(cx, |store, cx| store.reload(cx));
    }

    pub fn credentials(&self) -> &[Credential] {
        &self.credentials
    }

    pub fn ssh_keys(&self) -> &[SshKey] {
        &self.ssh_keys
    }

    pub fn tls_certificates(&self) -> &[TlsCertificate] {
        &self.tls_certificates
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let credentials = backend
            .call(|s| async move { dbplus_core::ops::credential::list_credentials(&s).await });
        let keys = backend.call(|s| async move { dbplus_core::ops::ssh::list_ssh_keys(&s).await });
        let certificates =
            backend.call(|s| async move { dbplus_core::ops::tls::list_tls_certificates(&s).await });
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let (credentials, keys, certificates) =
                (credentials.await, keys.await, certificates.await);
            let _ = this.update(cx, |this, cx| {
                if this.reads != read {
                    return;
                }
                match (credentials, keys, certificates) {
                    (Ok(c), Ok(k), Ok(t)) => {
                        this.credentials = c;
                        this.ssh_keys = k;
                        this.tls_certificates = t;
                        this.error = None;
                    }
                    (c, k, t) => {
                        let error = c.err().or(k.err()).or(t.err()).map(String::from);
                        log::error!("Could not load the vault lists: {error:?}");
                        this.error = error;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
