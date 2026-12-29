//! Daemon-owned serial channels.
//!
//! The daemon binds the canonical channels one HAND board declares via
//! `board.describe` - the board's own USB serial interfaces and any external
//! USB carriers it declares - owns their serial ports and retained capture
//! independently of CLI clients, and validates the per-DUT channel
//! configuration those channels run with. [`attribution`] maps one USB snapshot
//! to the board and its ports, [`config`] projects the per-DUT settings,
//! [`ring`] holds each channel's bounded capture history, [`serial`] is the
//! blocking I/O boundary, `worker` owns one port per channel, and [`manager`]
//! reconciles the binding with its workers and serves cursor-based attachments
//! with bounded delivery queues.

pub mod attribution;
pub mod config;
pub mod manager;
pub mod ring;
pub mod serial;
mod throughput;
// The worker is an implementation detail of the manager's binding.
mod worker;
