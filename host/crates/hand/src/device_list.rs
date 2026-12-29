use hand_contracts::{DeviceList, METHOD_DEVICE_LIST};

use crate::error::CliError;
use crate::ipc::{self, CallMode};
use crate::output;

pub(crate) fn run(json: bool) -> Result<(), CliError> {
    let endpoint = ipc::endpoint()?;
    let value = ipc::call(&endpoint, METHOD_DEVICE_LIST, None, CallMode::Local)?;
    let list: DeviceList = ipc::decode_answer(value, "device list")?;
    output::devices(&list, json)
}
