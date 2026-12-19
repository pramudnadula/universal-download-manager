use crate::protocol::Client;
use std::{io, path::Path};
use tokio::sync::broadcast;
use udm_service::{Service, StoreError};

#[derive(Clone)]
pub enum Link {}

impl Link {
    pub fn start(_: Service, _: &Path) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn changes(&self) -> broadcast::Receiver<()> {
        match *self {}
    }
    pub fn waiting(&self) -> Vec<Client> {
        match *self {}
    }
    pub fn decide(&self, _: &Client, _: bool) -> Result<(), StoreError> {
        match *self {}
    }
}
