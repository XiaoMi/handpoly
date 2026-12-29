pub mod call;
pub mod cli;
pub mod download;
pub mod dump;
pub mod output;
pub mod plugin_check;
pub mod plugin_info;
pub mod setup;

mod attach;
mod channel;
mod client;
#[cfg(windows)]
#[allow(unsafe_code)]
mod console;
mod console_mode;
mod daemon;
mod device_list;
mod error;
mod ipc;
mod spawn;
mod status;
mod sys;
mod tools;

#[cfg(test)]
mod test_support {
    use hand_contracts::CanonicalChannel;

    pub(crate) const SERIAL0: CanonicalChannel = CanonicalChannel::new("serial", 0);

    #[cfg(unix)]
    pub(crate) const SERIAL1: CanonicalChannel = CanonicalChannel::new("serial", 1);

    pub(crate) const SERIAL2: CanonicalChannel = CanonicalChannel::new("serial", 2);

    pub(crate) const SERIAL3: CanonicalChannel = CanonicalChannel::new("serial", 3);

    pub(crate) const HW_ID: &str = "05B8FFD649769855";

    pub(crate) const OTHER_HW_ID: &str = "1111111111111111";
}
